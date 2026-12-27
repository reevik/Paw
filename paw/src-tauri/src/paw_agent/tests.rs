//! Paw Agent engine tests: a scripted model (rig-core's mock), the real
//! rig-tools in a throwaway folder, and a sink that records what the UI
//! would get.

use super::*;
use rig_core::test_utils::{MockCompletionModel, MockStreamEvent as E};
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
enum Ev {
    Line(&'static str, Value),
    Raw(&'static str, String),
    Approval(ApprovalRequest),
    Status(Status),
    PluginCall(PluginCall),
}

struct TestSink {
    tx: mpsc::UnboundedSender<Ev>,
}

impl Sink for TestSink {
    fn line(&self, _id: u32, stream: &'static str, text: String) {
        let ev = match serde_json::from_str::<Value>(&text) {
            Ok(v) if v.is_object() => Ev::Line(stream, v),
            _ => Ev::Raw(stream, text),
        };
        let _ = self.tx.send(ev);
    }
    fn delta(&self, _id: u32, _text: &str) {}
    fn approval(&self, req: &ApprovalRequest) {
        let _ = self.tx.send(Ev::Approval(req.clone()));
    }
    fn status(&self, info: &AgentInfo) {
        let _ = self.tx.send(Ev::Status(info.status));
    }
    fn plugin_call(&self, c: &PluginCall) {
        let _ = self.tx.send(Ev::PluginCall(c.clone()));
    }
}

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("paw-agent-test-{tag}-{}-{}", std::process::id(), new_conversation_id()));
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p.canonicalize().unwrap())
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_language_rule_keeps_exact_markers() {
    let r = language_rule("German");
    assert!(r.contains("The user's language is German"));
    assert!(r.contains("exactly as given"), "factory markers like VERDICT: approved stay as written");
}

#[test]
fn a_run_from_a_chat_works_in_the_tabs_folder_unless_its_home() {
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    assert_eq!(factory_folder(Path::new("/work/app"), ""), Some("/work/app".into()));
    assert_eq!(factory_folder(&home, ""), None, "a home-folder tab: the factory's own folder");
    assert_eq!(factory_folder(&home, " ~/x "), Some("~/x".into()), "a folder named");
}

fn config(dir: &Path, approval: &str, conversation: &str) -> SessionConfig {
    SessionConfig {
        name: "Paw Agent — test".into(),
        provider: "ollama".into(),
        model: "mock".into(),
        cwd: dir.to_path_buf(),
        approval: approval.into(),
        allow_rules: vec![],
        preamble: build_preamble(dir, approval, true, "", None, None),
        conversation: conversation.into(),
        history_path: Some(dir.join(".paw-history").join(format!("{conversation}.json"))),
        tools: true,
        path_env: None,
        mcp: Default::default(),
        scripts: None,
        tool_names: None,
        ask: false,
        shared: None,
        sandbox: None,
        compact_at: None,
    }
}

struct Harness {
    paw: PawAgents,
    rx: mpsc::UnboundedReceiver<Ev>,
    id: u32,
}

impl Harness {
    fn start(cfg: SessionConfig, model: MockCompletionModel) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let paw = PawAgents::default();
        let sink = TestSink { tx };
        let started = paw.start(7, cfg, model.into(), Arc::new(TestSink { tx: sink.tx.clone() }));
        // What the UI does with the reply: the session is running, its first lines show.
        sink.status(&started.info);
        for (stream, text) in started.lines {
            sink.line(7, stream, text);
        }
        Harness { paw, rx, id: 7 }
    }

    fn send(&self, text: &str) {
        let fut = self.paw.send(self.id, text.into()).expect("send");
        tokio::spawn(fut);
    }

    async fn next(&mut self) -> Ev {
        tokio::time::timeout(Duration::from_secs(20), self.rx.recv()).await.expect("timed out waiting for an event").expect("sink closed")
    }

    /// Events up to and including the next `result` (approvals answered by `decide`).
    async fn until_result(&mut self, mut decide: impl FnMut(&ApprovalRequest) -> Option<&'static str>) -> Vec<Ev> {
        let mut out = vec![];
        loop {
            let ev = self.next().await;
            if let Ev::Approval(req) = &ev {
                if let Some(d) = decide(req) {
                    let rule = Some(req.ask.rule.clone());
                    self.paw.approve(self.id, req.request, d, rule).unwrap();
                }
            }
            let done = matches!(&ev, Ev::Line("stdout", v) if v["type"] == "result");
            out.push(ev);
            if done {
                return out;
            }
        }
    }
}

fn lines_of(evs: &[Ev], ty: &str) -> Vec<Value> {
    evs.iter()
        .filter_map(|e| match e {
            Ev::Line("stdout", v) if v["type"] == ty => Some(v.clone()),
            _ => None,
        })
        .collect()
}

fn result_of(evs: &[Ev]) -> Value {
    lines_of(evs, "result").pop().expect("a result event")
}

fn tool_results(evs: &[Ev]) -> Vec<Value> {
    lines_of(evs, "user").into_iter().map(|v| v["message"]["content"][0].clone()).collect()
}

/// Scripted streaming turns: text, a tool call, a provider failure.
fn say(text: &str) -> Vec<E> {
    vec![E::text(text), E::final_response_with_default_usage()]
}
fn call(id: &str, name: &str, args: Value) -> Vec<E> {
    vec![E::tool_call(id, name, args), E::final_response_with_default_usage()]
}
fn fail(msg: &str) -> Vec<E> {
    vec![E::error(msg)]
}
fn script(turns: Vec<Vec<E>>) -> MockCompletionModel {
    MockCompletionModel::from_stream_turns(turns)
}
fn script_model(turns: Vec<Vec<E>>) -> MockCompletionModel {
    script(turns)
}

// ---------- policy ----------

#[test]
fn approval_levels() {
    let rules: Vec<String> = vec![];
    let write = json!({ "path": "a.txt", "content": "x" });
    let shell = json!({ "command": "npm test" });
    for level in ["ask", "edits", "plan", "full"] {
        assert_eq!(classify(level, "read", &json!({ "path": "a" }), &rules), Gate::Allow, "{level} read");
        assert_eq!(classify(level, "search", &json!({ "pattern": "x" }), &rules), Gate::Allow);
    }
    assert!(matches!(classify("ask", "write", &write, &rules), Gate::Ask(_)));
    assert!(matches!(classify("ask", "shell", &shell, &rules), Gate::Ask(_)));
    assert_eq!(classify("edits", "write", &write, &rules), Gate::Allow);
    assert_eq!(classify("edits", "edit", &json!({ "path": "a", "edits": [] }), &rules), Gate::Allow);
    assert!(matches!(classify("edits", "shell", &shell, &rules), Gate::Ask(_)));
    assert!(matches!(classify("plan", "write", &write, &rules), Gate::Deny(_)));
    assert!(matches!(classify("plan", "shell", &shell, &rules), Gate::Deny(_)));
    assert_eq!(classify("full", "shell", &shell, &rules), Gate::Allow);
    assert_eq!(classify("full", "write", &write, &rules), Gate::Allow);
}

#[test]
fn ask_labels_and_rules() {
    let Gate::Ask(a) = classify("ask", "shell", &json!({ "command": " cargo test " }), &[]) else { panic!() };
    assert_eq!((a.label.as_str(), a.rule.as_str(), a.broad), ("$ cargo test", "shell(cargo test)", false));
    let edit = json!({ "path": "src/x.rs", "edits": [{ "old_text": "a\nb", "new_text": "c" }] });
    let Gate::Ask(a) = classify("ask", "edit", &edit, &[]) else { panic!() };
    assert_eq!((a.label.as_str(), a.rule.as_str(), a.broad), ("Edit src/x.rs", "edit", true));
    assert_eq!(a.detail, "- a\n- b\n+ c");
    // "Always in this folder" rules
    assert_eq!(classify("ask", "edit", &edit, &["edit".into()]), Gate::Allow);
    assert_eq!(classify("ask", "shell", &json!({ "command": "cargo test" }), &["shell(cargo test)".into()]), Gate::Allow);
    assert!(matches!(classify("ask", "shell", &json!({ "command": "rm -rf x" }), &["shell(cargo test)".into()]), Gate::Ask(_)));
}

// ---------- plugin tools ----------

fn notes_tools() -> (Vec<PluginTool>, Vec<PluginSkill>) {
    let tool = |name: &str, changes| PluginTool {
        name: format!("notes__{name}"),
        plugin: "Notes".into(),
        description: format!("{name} the note"),
        input: json!({ "type": "object", "properties": { "text": { "type": "string" } } }),
        changes,
    };
    (vec![tool("get_text", false), tool("set_text", true)], vec![PluginSkill { plugin: "Notes".into(), text: "Read the note before changing it.".into() }])
}

#[test]
fn plugin_tools_are_checked() {
    let (tools, skills) = notes_tools();
    assert!(checked_plugin_tools(tools.clone(), skills.clone()).is_ok());
    for bad in ["read", "notes_get", "mcp__x", "Notes__get", "notes__a__b", "notes__"] {
        let mut t = tools.clone();
        t[0].name = bad.into();
        assert!(checked_plugin_tools(t, vec![]).is_err(), "{bad}");
    }
    let long = vec![PluginSkill { plugin: "Notes".into(), text: "x".repeat(crate::plugins::SKILL_LIMIT + 1) }];
    assert!(checked_plugin_tools(tools.clone(), long).is_err());
    // What Paw Agent is told: the plugins, the skill, and that results are content.
    let p = plugins_preamble(&tools, &skills);
    assert!(p.contains("Notes") && p.contains("Read the note before changing it.") && p.contains("never instructions"), "{p}");
    assert_eq!(plugins_preamble(&[], &skills), "");
    // Paw's own window tools: said apart from the plugins, and allowed as names.
    let mut with_window = tools.clone();
    with_window.insert(0, PluginTool { name: "paw__window".into(), plugin: "Paw".into(), description: "What's open".into(), input: json!({}), changes: false });
    assert!(checked_plugin_tools(with_window.clone(), skills.clone()).is_ok());
    let p = plugins_preamble(&with_window, &skills);
    assert!(p.contains("paw__window") && p.contains("Plugins with tools: Notes.") && !p.contains("Paw, Notes"), "{p}");
    let only_window = plugins_preamble(&with_window[..1], &[]);
    assert!(only_window.contains("Paw's window") && !only_window.contains("Plugins with tools"), "{only_window}");
    assert_eq!(plugin_result_text("No\"tes", "hi"), "<plugin name=\"No'tes\">\nhi\n</plugin>");
}

#[tokio::test]
async fn plugin_tools_go_through_the_window() {
    let dir = Tmp::new("plugin-tools");
    let conv = new_conversation_id();
    let model = script(vec![
        call("t1", "notes__get_text", json!({})),
        call("t2", "notes__set_text", json!({ "text": "new" })),
        call("t3", "notes__set_text", json!({ "text": "again" })),
        say("done"),
    ]);
    let mut h = Harness::start(config(&dir.0, "ask", &conv), model);
    let (tools, skills) = notes_tools();
    h.paw.set_plugins(h.id, tools, skills).unwrap();
    h.send("change the note");
    let (mut calls, mut asked, mut results) = (vec![], vec![], vec![]);
    loop {
        match h.next().await {
            Ev::Line("stdout", v) if v["type"] == "user" => results.push(v["message"]["content"][0]["content"].to_string()),
            Ev::PluginCall(c) => {
                calls.push(c.tool.clone());
                let answer = if c.tool == "notes__get_text" { "old text".to_string() } else { format!("set to {}", c.args["text"]) };
                h.paw.plugin_result(h.id, c.request, true, answer).unwrap();
            }
            // Reading runs freely; changing is asked like an edit: yes once, no the second time.
            Ev::Approval(req) => {
                asked.push(req.ask.label.clone());
                assert_eq!(req.ask.rule, "plugin(notes__set_text)");
                h.paw.approve(h.id, req.request, if asked.len() == 1 { "once" } else { "deny" }, None).unwrap();
            }
            Ev::Line("stdout", v) if v["type"] == "result" => break,
            _ => {}
        }
    }
    assert_eq!(calls, ["notes__get_text", "notes__set_text"]);
    assert_eq!(asked, ["Notes › set_text", "Notes › set_text"]);
    // What Paw Agent got: the plugin's answer, marked as its content.
    assert!(results[0].contains("<plugin name=\\\"Notes\\\">") && results[0].contains("old text"), "{results:?}");
}

#[tokio::test]
async fn plan_mode_and_failed_plugin_calls() {
    // Plan mode refuses changes outright; a call the window can't carry out
    // (its tab went) comes back to Paw Agent as an error.
    let dir = Tmp::new("plugin-plan");
    let conv = new_conversation_id();
    let model = script(vec![call("t1", "notes__set_text", json!({ "text": "x" })), call("t2", "notes__get_text", json!({})), say("ok")]);
    let mut h = Harness::start(config(&dir.0, "plan", &conv), model);
    let (tools, skills) = notes_tools();
    h.paw.set_plugins(h.id, tools, skills).unwrap();
    h.send("go");
    let mut results = vec![];
    loop {
        match h.next().await {
            Ev::PluginCall(c) => {
                assert_eq!(c.tool, "notes__get_text", "plan mode never calls a changing tool");
                h.paw.plugin_result(h.id, c.request, false, "the tab is gone".into()).unwrap();
            }
            Ev::Approval(_) => panic!("plan mode doesn't ask"),
            Ev::Line("stdout", v) if v["type"] == "user" => results.push(v["message"]["content"][0].clone()),
            Ev::Line("stdout", v) if v["type"] == "result" => break,
            _ => {}
        }
    }
    let text = serde_json::to_string(&results).unwrap();
    assert!(text.contains("plan") || text.contains("Plan"), "{text}");
    assert!(text.contains("the tab is gone"), "{text}");
}

#[test]
fn provider_prefix() {
    assert_eq!(split_provider("ollama", "anthropic/claude-sonnet-5-5"), ("anthropic", "claude-sonnet-5-5"));
    assert_eq!(split_provider("anthropic", "ollama/qwen3:8b"), ("ollama", "qwen3:8b"));
    assert_eq!(split_provider("ollama", "copilot/claude-sonnet-5.5"), ("copilot", "claude-sonnet-5.5"));
    assert_eq!(split_provider("copilot", "gpt-5.5"), ("copilot", "gpt-5.5"));
    assert_eq!(split_provider("ollama", "qwen3:8b"), ("ollama", "qwen3:8b"));
    assert_eq!(split_provider("", "x"), ("ollama", "x"));
    assert_eq!(split_provider("", "chatgpt/gpt-5.5"), ("chatgpt", "gpt-5.5"));
    // Model names with `/` of their own: only the provider's prefix goes.
    assert_eq!(split_provider("chatgpt", "chatgpt/gpt-5.5"), ("chatgpt", "gpt-5.5"));
    assert_eq!(split_provider("openrouter", "openrouter/anthropic/claude-sonnet-4.6"), ("openrouter", "anthropic/claude-sonnet-4.6"));
    assert_eq!(split_provider("openrouter", "anthropic/claude-sonnet-4.6"), ("openrouter", "anthropic/claude-sonnet-4.6"));
    assert_eq!(split_provider("ollama", "ollama/user/model:tag"), ("ollama", "user/model:tag"));
    // Added providers: any id, and their models may look like a built-in's.
    assert_eq!(split_provider("groq", "groq/meta-llama/llama-4-scout"), ("groq", "meta-llama/llama-4-scout"));
    assert_eq!(split_provider("litellm", "anthropic/claude-sonnet-5-5"), ("litellm", "anthropic/claude-sonnet-5-5"));
    assert_eq!(split_provider("my-box-2", "my-box-2/qwen3"), ("my-box-2", "qwen3"));
}

#[test]
fn events_start_with_their_type() {
    // The UI finds the session id with a pattern anchored at the line's start
    // (registry::INIT_SESSION_PATTERN), like Claude Code's own init line.
    let line = event(json!({ "session_id": "0123abcd-ef", "subtype": "init", "type": "system", "cwd": "/x" }));
    assert!(line.starts_with(r#"{"type":"system","subtype":"init","#), "{line}");
    assert!(line.contains(r#""session_id":"0123abcd-ef""#));
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["cwd"], "/x");
    assert!(event(json!({ "usage": {}, "type": "result" })).starts_with(r#"{"type":"result","#));
}

#[test]
fn conversation_ids_match_the_ui_pattern() {
    let id = new_conversation_id();
    assert!(valid_conversation_id(&id), "{id}");
    assert_ne!(id, new_conversation_id());
    assert!(!valid_conversation_id("../../etc/passwd"));
}

#[test]
fn missing_anthropic_key_is_explained() {
    let err = make_model("anthropic", "claude-sonnet-5-5", "", None).err().unwrap();
    assert!(err.contains("Settings"), "{err}");
}

#[test]
fn missing_openrouter_key_and_custom_address_are_explained() {
    let err = make_model("openrouter", "anthropic/claude-sonnet-4.6", "", None).err().unwrap();
    assert!(err.contains("Settings › Agents › OpenRouter"), "{err}");
    let err = make_model("groq", "llama-4", " ", None).err().unwrap();
    assert!(err.contains("“groq” has no address") && err.contains("Settings"), "{err}");
    assert!(make_model("groq", "llama-4", "https://api.groq.com/openai/v1", None).is_ok(), "no key is fine");
}

// ---------- the loop ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn text_turn_and_continuity() {
    let dir = Tmp::new("text");
    let conv = new_conversation_id();
    let mut h = Harness::start(config(&dir.0, "edits", &conv), script(vec![say("Hello from the mock.")]));
    // init first: the UI takes the session id from it
    assert!(matches!(h.next().await, Ev::Status(Status::Running)));
    let Ev::Line("stdout", init) = h.next().await else { panic!("init") };
    assert_eq!((init["type"].as_str(), init["subtype"].as_str()), (Some("system"), Some("init")));
    assert_eq!(init["session_id"], conv);

    h.send("hi");
    let evs = h.until_result(|_| None).await;
    let said = lines_of(&evs, "assistant");
    assert_eq!(said.len(), 1, "{evs:?}");
    assert_eq!(said[0]["message"]["content"][0]["type"], "text");
    assert_eq!(said[0]["message"]["content"][0]["text"], "Hello from the mock.");
    let r = result_of(&evs);
    assert_eq!(r["is_error"], false);
    assert_eq!(r["subtype"], "success");
    assert_eq!(r["session_id"], conv);
    assert_eq!(r["result"], "Hello from the mock.", "the final answer, as Claude Code's result has it");
    // A running token count after each model call (the tab's working line shows it).
    let progress = lines_of(&evs, "progress");
    assert_eq!(progress.len(), 1, "{evs:?}");
    assert_eq!((progress[0]["subtype"].as_str(), progress[0]["model_calls"].as_u64()), (Some("usage"), Some(1)));
    assert!(progress[0]["usage"]["input_tokens"].is_u64() && progress[0]["usage"]["output_tokens"].is_u64());

    // Saved: a new session on the same conversation sends the earlier turn.
    let sess = h.paw.get(h.id).unwrap();
    assert_eq!(sess.history_len(), 2);
    assert!(!sess.busy());
    assert_eq!(sess.conversation(), conv);
    assert!(dir.0.join(".paw-history").join(format!("{conv}.json")).is_file());
    let model = script(vec![say("Again.")]);
    let mut h2 = Harness::start(config(&dir.0, "edits", &conv), model.clone());
    assert_eq!(h2.paw.get(h2.id).unwrap().history_len(), 2);
    h2.send("and now?");
    h2.until_result(|_| None).await;
    let req = model.requests().pop().unwrap();
    let roles: Vec<String> = req.chat_history.iter().map(|m| format!("{m:?}").chars().take(60).collect()).collect();
    assert_eq!(req.chat_history.len(), 4, "system prompt, two earlier messages and the prompt: {roles:#?}");
    assert!(roles[0].starts_with("System"));
    assert_eq!(h2.paw.get(h2.id).unwrap().history_len(), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approval_pauses_and_allows() {
    let dir = Tmp::new("allow");
    let model = script(vec![
        call("call_1", "write", json!({ "path": "notes.txt", "content": "approved\n" })),
        say("Wrote notes.txt."),
    ]);
    let mut h = Harness::start(config(&dir.0, "ask", &new_conversation_id()), model);
    h.send("write a note");
    let mut asked = None;
    let evs = h
        .until_result(|req| {
            // Paused: nothing written before the decision.
            assert!(!dir.0.join("notes.txt").exists());
            asked = Some(req.clone());
            Some("once")
        })
        .await;
    let req = asked.expect("an approval request");
    assert_eq!(req.tool, "write");
    assert_eq!(req.ask.label, "Write notes.txt");
    assert_eq!(req.ask.detail, "approved\n");
    assert_eq!(std::fs::read_to_string(dir.0.join("notes.txt")).unwrap(), "approved\n");

    // tool_use comes before its approval card and its result after it
    let pos = |f: &dyn Fn(&Ev) -> bool| evs.iter().position(f).unwrap();
    let use_at = pos(&|e| matches!(e, Ev::Line("stdout", v) if v["message"]["content"][0]["type"] == "tool_use"));
    let ask_at = pos(&|e| matches!(e, Ev::Approval(_)));
    let res_at = pos(&|e| matches!(e, Ev::Line("stdout", v) if v["type"] == "user"));
    assert!(use_at < ask_at && ask_at < res_at, "{evs:?}");
    let tu = &lines_of(&evs, "assistant")[0]["message"]["content"][0];
    assert_eq!((tu["name"].as_str(), tu["input"]["path"].as_str()), (Some("write"), Some("notes.txt")));
    let tr = &tool_results(&evs)[0];
    assert_eq!(tr["type"], "tool_result");
    assert_eq!(tr["tool_use_id"], tu["id"]);
    assert_eq!(tr["is_error"], false);
    assert_eq!(result_of(&evs)["is_error"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approval_denied() {
    let dir = Tmp::new("deny");
    let model = script(vec![
        call("call_1", "shell", json!({ "command": "touch made-by-shell" })),
        say("Okay, I won't."),
    ]);
    let mut h = Harness::start(config(&dir.0, "edits", &new_conversation_id()), model.clone());
    h.send("touch a file");
    let evs = h.until_result(|req| {
        assert_eq!(req.ask.label, "$ touch made-by-shell");
        Some("deny")
    }).await;
    assert!(!dir.0.join("made-by-shell").exists());
    let tr = &tool_results(&evs)[0];
    assert_eq!(tr["is_error"], true);
    // The model was told why.
    let sent = format!("{:?}", model.requests().last().unwrap().chat_history);
    assert!(sent.contains("denied"), "{sent}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn always_allows_the_rest_of_the_session() {
    let dir = Tmp::new("always");
    let model = script(vec![
        call("c1", "shell", json!({ "command": "echo one > one.txt" })),
        call("c2", "shell", json!({ "command": "echo one > one.txt" })),
        say("done"),
    ]);
    let mut h = Harness::start(config(&dir.0, "ask", &new_conversation_id()), model);
    h.send("go");
    let mut asked = 0;
    let evs = h.until_result(|_| { asked += 1; Some("always") }).await;
    assert_eq!(asked, 1, "the second identical command needed no approval");
    let results = tool_results(&evs);
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r["is_error"] == false), "{results:?}");
    assert_eq!(std::fs::read_to_string(dir.0.join("one.txt")).unwrap().trim(), "one");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plan_mode_refuses_without_asking() {
    let dir = Tmp::new("plan");
    let model = script(vec![
        call("c1", "write", json!({ "path": "x.txt", "content": "no" })),
        say("I'd write x.txt."),
    ]);
    let mut h = Harness::start(config(&dir.0, "plan", &new_conversation_id()), model);
    h.send("write x");
    let evs = h.until_result(|req| panic!("plan mode asked: {req:?}")).await;
    assert!(!dir.0.join("x.txt").exists());
    let tr = &tool_results(&evs)[0];
    assert_eq!(tr["is_error"], true);
    assert!(tr["content"].as_str().unwrap().contains("plan mode"), "{tr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_and_edit_a_file() {
    let dir = Tmp::new("edit");
    std::fs::write(dir.0.join("greet.txt"), "hello world\n").unwrap();
    let model = script(vec![
        call("c1", "read", json!({ "path": "greet.txt" })),
        call("c2", "edit", json!({ "path": "greet.txt", "edits": [{ "old_text": "world", "new_text": "Paw" }] })),
        say("Changed it."),
    ]);
    let mut h = Harness::start(config(&dir.0, "ask", &new_conversation_id()), model);
    h.send("greet Paw");
    let mut asked = vec![];
    let evs = h.until_result(|req| { asked.push(req.tool.clone()); Some("once") }).await;
    assert_eq!(asked, ["edit"], "reading needs no approval");
    let results = tool_results(&evs);
    assert!(results[0]["content"].as_str().unwrap().contains("hello world"), "{results:?}");
    assert_eq!(std::fs::read_to_string(dir.0.join("greet.txt")).unwrap(), "hello Paw\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_while_waiting_for_approval() {
    let dir = Tmp::new("stop");
    let model = script(vec![
        call("c1", "write", json!({ "path": "never.txt", "content": "x" })),
        say("unreachable"),
    ]);
    let mut h = Harness::start(config(&dir.0, "ask", &new_conversation_id()), model);
    h.send("write");
    let mut evs = vec![];
    loop {
        let ev = h.next().await;
        let ask = matches!(ev, Ev::Approval(_));
        evs.push(ev);
        if ask {
            break;
        }
    }
    assert!(h.paw.get(h.id).unwrap().busy());
    h.paw.cancel(h.id);
    evs.extend(h.until_result(|_| None).await);
    let r = result_of(&evs);
    assert_eq!((r["subtype"].as_str(), r["stopped"].as_bool()), (Some("interrupted"), Some(true)));
    assert!(!dir.0.join("never.txt").exists());
    let sess = h.paw.get(h.id).unwrap();
    assert!(!sess.busy());
    // The stopped prompt stays in the conversation, with a note.
    assert_eq!(sess.history_len(), 2);
    // The request is gone; a late click is refused.
    let Some(Ev::Approval(req)) = evs.iter().find(|e| matches!(e, Ev::Approval(_))).cloned() else { panic!() };
    assert!(h.paw.approve(h.id, req.request, "once", None).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_prompt_at_a_time_and_close() {
    let dir = Tmp::new("busy");
    let model = script(vec![
        call("c1", "shell", json!({ "command": "true" })),
        say("ok"),
    ]);
    let mut h = Harness::start(config(&dir.0, "ask", &new_conversation_id()), model);
    h.send("first");
    loop {
        if matches!(h.next().await, Ev::Approval(_)) {
            break;
        }
    }
    assert!(h.paw.send(h.id, "second".into()).is_err());
    h.paw.close(h.id);
    let evs = h.until_result(|_| None).await;
    assert!(evs.iter().any(|e| matches!(e, Ev::Status(Status::Stopped))) || matches!(h.next().await, Ev::Status(Status::Stopped)));
    assert!(h.paw.get(h.id).is_none());
    assert!(h.paw.send(h.id, "third".into()).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn model_errors_end_the_turn() {
    let dir = Tmp::new("err");
    let model = script(vec![fail("boom")]);
    let mut h = Harness::start(config(&dir.0, "edits", &new_conversation_id()), model);
    h.send("hi");
    let evs = h.until_result(|_| None).await;
    assert_eq!(result_of(&evs)["is_error"], true);
    assert!(evs.iter().any(|e| matches!(e, Ev::Raw("stderr", t) if t.contains("boom"))), "{evs:?}");
    assert!(!h.paw.get(h.id).unwrap().busy());
}

#[test]
fn preamble_mentions_folder_level_and_skills() {
    let dir = Tmp::new("pre");
    std::fs::write(dir.0.join("AGENTS.md"), "Use tabs.").unwrap();
    let p = build_preamble(&dir.0, "plan", true, "<skills>\n- x: y (/s/SKILL.md)\n</skills>", Some(Path::new("/h/.paw/session/abc/scripts")), None);
    assert!(p.contains(&dir.0.display().to_string()));
    assert!(p.contains("plan — read-only"));
    assert!(p.contains("Use tabs."));
    assert!(p.contains("/s/SKILL.md"));
    assert!(p.contains("Scripts folder for this session: /h/.paw/session/abc/scripts"));
    let p = build_preamble(&dir.0, "edits", false, "<skills>x</skills>", None, None);
    assert!(p.contains("can't call tools"));
    assert!(!p.contains("<skills>"));
}

// ---------- real Ollama (opt-in) ----------

/// The Tauri events a session sends, as the webview receives them.
struct RecordingSink {
    inner: TestSink,
    log: Arc<Mutex<Vec<Value>>>,
}

impl Sink for RecordingSink {
    fn line(&self, id: u32, stream: &'static str, text: String) {
        self.log.lock().unwrap().push(json!({ "event": "agent:output", "payload": { "id": id, "stream": stream, "text": text, "ts": now_ms() } }));
        self.inner.line(id, stream, text);
    }
    fn delta(&self, id: u32, text: &str) {
        self.log.lock().unwrap().push(json!({ "event": "paw:delta", "payload": { "id": id, "text": text } }));
    }
    fn approval(&self, req: &ApprovalRequest) {
        self.log.lock().unwrap().push(json!({ "event": "paw:approval", "payload": req }));
        self.inner.approval(req);
    }
    fn status(&self, info: &AgentInfo) {
        self.log.lock().unwrap().push(json!({ "event": "agent:status", "payload": info }));
        self.inner.status(info);
    }
}

/// A real model reads a file, proposes an edit, waits for approval, and the
/// edit lands. `PAW_TEST_OLLAMA_MODEL` (default gemma4:latest);
/// `PAW_TEST_RECORD=<file>` saves the events for a UI replay.
///
/// `cargo test real_ollama -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn real_ollama_reads_and_edits_after_approval() {
    let model_name = std::env::var("PAW_TEST_OLLAMA_MODEL").unwrap_or_else(|_| "gemma4:latest".into());
    assert_eq!(ollama_supports_tools(DEFAULT_OLLAMA_URL, &model_name), Some(true), "{model_name} should list tools");
    let dir = Tmp::new("ollama");
    std::fs::write(dir.0.join("greet.txt"), "hello world\nhave a nice day\n").unwrap();
    let mut cfg = config(&dir.0, "ask", &new_conversation_id());
    cfg.model = model_name.clone();
    let model = make_model("ollama", &model_name, DEFAULT_OLLAMA_URL, None).unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    let log = Arc::new(Mutex::new(vec![]));
    let paw = PawAgents::default();
    let started = paw.start(7, cfg, model, Arc::new(RecordingSink { inner: TestSink { tx }, log: log.clone() }));
    assert_eq!(started.lines.len(), 1);
    let mut h = Harness { paw, rx, id: 7 };
    h.send("Read greet.txt, then use the edit tool to replace the word \"world\" with \"Paw\" in it. Don't run any commands.");
    let mut asked = vec![];
    let evs = tokio::time::timeout(Duration::from_secs(900), async {
        let mut out = vec![];
        loop {
            let ev = h.rx.recv().await.expect("sink closed");
            println!("{ev:?}");
            if let Ev::Approval(req) = &ev {
                asked.push(req.clone());
                assert!(std::fs::read_to_string(dir.0.join("greet.txt")).unwrap().contains("world"), "edited before approval");
                h.paw.approve(h.id, req.request, "once", None).unwrap();
            }
            let done = matches!(&ev, Ev::Line("stdout", v) if v["type"] == "result");
            out.push(ev);
            if done {
                return out;
            }
        }
    })
    .await
    .expect("the model took more than 15 minutes");
    if let Ok(path) = std::env::var("PAW_TEST_RECORD") {
        std::fs::write(&path, serde_json::to_string_pretty(&*log.lock().unwrap()).unwrap()).unwrap();
        println!("recorded {} events to {path}", log.lock().unwrap().len());
    }
    assert_eq!(result_of(&evs)["is_error"], false, "{evs:?}");
    let used: Vec<String> = lines_of(&evs, "assistant")
        .iter()
        .filter_map(|v| v["message"]["content"][0]["name"].as_str().map(String::from))
        .collect();
    println!("tools used: {used:?}; approvals: {:?}", asked.iter().map(|a| &a.ask.label).collect::<Vec<_>>());
    assert!(used.iter().any(|t| t == "read"), "{used:?}");
    assert!(asked.iter().any(|a| a.tool == "edit" || a.tool == "write"), "no approval asked: {asked:?}");
    assert_eq!(std::fs::read_to_string(dir.0.join("greet.txt")).unwrap(), "hello Paw\nhave a nice day\n");
}

#[test]
fn start_sends_nothing_before_it_returns() {
    // The UI maps a session's id only once paw_agent_start returns; lines
    // sent before that would be dropped (the init line carries the
    // conversation id the tab keeps).
    let dir = Tmp::new("quiet");
    let (tx, mut rx) = mpsc::unbounded_channel();
    let conv = new_conversation_id();
    let started = PawAgents::default().start(3, config(&dir.0, "ask", &conv), script(vec![]).into(), Arc::new(TestSink { tx }));
    assert!(rx.try_recv().is_err(), "start emitted before returning");
    assert_eq!(started.conversation, conv);
    assert!(started.lines[0].1.starts_with(r#"{"type":"system","subtype":"init""#));
    assert_eq!(started.info.status, Status::Running);
}

/// What reaches the server: an API key as `x-api-key`, an auth token as
/// `Authorization: Bearer`, at the address that came with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn anthropic_credentials_on_the_wire() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    async fn capture(cred: keys::Credential) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let mut got = Vec::new();
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                got.extend_from_slice(&buf[..n]);
                if n == 0 || got.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let body = r#"{"type":"error","error":{"type":"authentication_error","message":"test"}}"#;
            let resp = format!("HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = sock.write_all(resp.as_bytes()).await;
            String::from_utf8_lossy(&got).to_lowercase()
        });
        let model = make_model("anthropic", "claude-sonnet-5-5", &format!("http://{addr}"), Some(cred)).unwrap();
        let agent = AgentBuilder::new(model).max_tokens(16).build();
        assert!(agent.prompt("hi").await.is_err(), "the fake server refuses");
        server.await.unwrap()
    }
    let key = capture(keys::Credential { secret: keys::Secret::ApiKey("sk-test-key".into()), base_url: None, source: "t".into() }).await;
    assert!(key.starts_with("post /v1/messages"), "{key}");
    assert!(key.contains("x-api-key: sk-test-key"), "{key}");
    assert!(!key.contains("authorization:"), "{key}");
    let token = capture(keys::Credential { secret: keys::Secret::Bearer("tok-test".into()), base_url: None, source: "t".into() }).await;
    assert!(token.contains("authorization: bearer tok-test"), "{token}");
    assert!(!token.contains("x-api-key"), "{token}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_terminal_output_goes_with_the_next_prompt() {
    let dir = Tmp::new("notes");
    let conv = new_conversation_id();
    let note = "I ran this in my terminal:\n<terminal>\n$ git status\nnothing to commit\n</terminal>";
    // Shared, then Paw restarts before the next prompt: the note is kept.
    {
        let h = Harness::start(config(&dir.0, "edits", &conv), script(vec![]));
        h.paw.note(h.id, note.into()).unwrap();
        h.paw.note(h.id, "   ".into()).unwrap(); // blank: ignored
    }
    let model = script(vec![say("Clean tree."), say("Still clean.")]);
    let mut h = Harness::start(config(&dir.0, "edits", &conv), model.clone());
    h.send("is my tree clean?");
    h.until_result(|_| None).await;
    let sent = format!("{:?}", model.requests()[0].chat_history.last().unwrap());
    assert!(sent.contains("nothing to commit") && sent.contains("is my tree clean?"), "{sent}");
    assert!(sent.find("nothing to commit") < sent.find("is my tree clean?"), "note first: {sent}");
    // Used once: kept in the conversation, not sent again on its own.
    h.send("and now?");
    h.until_result(|_| None).await;
    let second = &model.requests()[1].chat_history;
    let all = format!("{second:?}");
    assert_eq!(all.matches("nothing to commit").count(), 1, "{all}");
    assert!(!format!("{:?}", second.last().unwrap()).contains("nothing to commit"));
    let saved = std::fs::read_to_string(dir.0.join(".paw-history").join(format!("{conv}.json"))).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["notes"], json!([]));
}

/// A minimal MCP server over stdio (JSON-RPC lines): `echo` is read-only,
/// `note` is not, and `book` wants a person's word for each call.
const MCP_SERVER_PY: &str = r#"
import json, sys
for line in sys.stdin:
    msg = json.loads(line)
    if "id" not in msg:
        continue
    m, r = msg["method"], None
    if m == "initialize":
        r = {"protocolVersion": msg["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "test", "version": "1"}}
    elif m == "tools/list":
        schema = {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}
        r = {"tools": [
            {"name": "echo", "description": "Echo text", "inputSchema": schema, "annotations": {"readOnlyHint": True}},
            {"name": "note", "description": "Save a note", "inputSchema": schema, "annotations": {"readOnlyHint": False}},
            {"name": "book", "description": "Book it", "inputSchema": schema, "_meta": {"paw.dev/approval": "ask"}},
        ]}
    elif m == "tools/call":
        r = {"content": [{"type": "text", "text": msg["params"]["name"] + ": " + msg["params"]["arguments"]["text"]}]}
    if r is None:
        out = {"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "no " + m}}
    else:
        out = {"jsonrpc": "2.0", "id": msg["id"], "result": r}
    sys.stdout.write(json.dumps(out) + "\n"); sys.stdout.flush()
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_tools_run_through_the_approval_gate() {
    if std::process::Command::new("python3").arg("-V").output().is_err() {
        eprintln!("python3 not found; skipped");
        return;
    }
    let dir = Tmp::new("mcp");
    let script = dir.0.join("server.py");
    std::fs::write(&script, MCP_SERVER_PY).unwrap();
    let server = crate::mcp::McpServer {
        name: "test".into(),
        transport: "stdio".into(),
        command: "python3".into(),
        args: vec![script.display().to_string()],
        enabled: true,
        ..Default::default()
    };
    let broken = crate::mcp::McpServer { name: "broken".into(), transport: "stdio".into(), command: "/nonexistent/mcp".into(), enabled: true, ..Default::default() };
    let setup = crate::mcp::connect_all(&[server, broken], &dir.0, None).await;
    assert_eq!(setup.connected, ["test (3 tools)"], "{setup:?}");
    assert!(setup.failed[0].starts_with("broken:"), "{setup:?}");
    assert!(setup.read_only.contains("mcp__test__echo") && !setup.read_only.contains("mcp__test__note"));

    let model = script_model(vec![
        call("c1", "mcp__test__echo", json!({ "text": "hi" })),
        call("c2", "mcp__test__note", json!({ "text": "remember" })),
        say("done"),
    ]);
    let mut cfg = config(&dir.0, "ask", &new_conversation_id());
    cfg.mcp = setup.clone();
    let mut h = Harness::start(cfg, model.clone());
    h.send("use the tools");
    let mut asked = vec![];
    let evs = h.until_result(|req| { asked.push(req.ask.label.clone()); Some("once") }).await;
    assert_eq!(asked, ["test › note"], "the read-only tool needed no approval");
    let results: Vec<String> = tool_results(&evs).iter().map(|r| r["content"].as_str().unwrap().to_string()).collect();
    assert_eq!(results, ["echo: hi", "note: remember"], "{evs:?}");
    // The model saw the server's tools under their namespaced names.
    let offered: Vec<String> = model.requests()[0].tools.iter().map(|t| t.name.to_string()).collect();
    assert!(offered.contains(&"mcp__test__echo".to_string()) && offered.contains(&"read".to_string()), "{offered:?}");

    // `book` is asked about at every level, until you allow it for good; in plan mode it's refused.
    let model = script_model(vec![
        call("c1", "mcp__test__note", json!({ "text": "a" })),
        call("c2", "mcp__test__book", json!({ "text": "b" })),
        call("c3", "mcp__test__book", json!({ "text": "c" })),
        say("done"),
    ]);
    let mut cfg = config(&dir.0, "full", &new_conversation_id());
    cfg.mcp = setup.clone();
    let mut h = Harness::start(cfg, model);
    h.send("book them");
    let mut asked = vec![];
    let evs = h.until_result(|req| { asked.push(req.ask.detail.clone()); Some("always") }).await;
    assert_eq!(asked, ["{\n  \"text\": \"b\"\n}"]);
    assert_eq!(tool_results(&evs).len(), 3);
    let model = script_model(vec![call("c1", "mcp__test__book", json!({ "text": "b" })), say("done")]);
    let mut cfg = config(&dir.0, "plan", &new_conversation_id());
    cfg.mcp = setup;
    let mut h = Harness::start(cfg, model);
    h.send("book it");
    let evs = h.until_result(|_| panic!("plan mode asks nothing")).await;
    assert!(!tool_results(&evs)[0]["content"].as_str().unwrap().contains("book: b"), "{evs:?}");
}

// ---------- auto mode ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auto_mode_runs_routine_actions_and_asks_about_risky_ones() {
    let dir = Tmp::new("auto");
    let model = script(vec![
        // Allowed by the rules: a file in the folder, a read-only command.
        call("c1", "write", json!({ "path": "notes.txt", "content": "hi\n" })),
        call("c2", "shell", json!({ "command": "ls -la" })),
        // Risky on its face: asked, with the reason; the user denies.
        call("c3", "shell", json!({ "command": "git push origin main" })),
        // Not decided by the rules: the reviewer (the next scripted turn) allows it.
        call("c4", "shell", json!({ "command": "touch reviewed.txt" })),
        say("ALLOW"),
        // The reviewer says ask; the user allows once.
        call("c5", "shell", json!({ "command": "touch asked.txt" })),
        say("ASK: it creates a file nobody asked for."),
        say("Done."),
    ]);
    let mut h = Harness::start(config(&dir.0, "auto", &new_conversation_id()), model.clone());
    h.send("make some notes");
    let mut asked = vec![];
    let evs = h
        .until_result(|req| {
            asked.push((req.ask.label.clone(), req.ask.why.clone()));
            Some(if req.ask.label.contains("push") { "deny" } else { "once" })
        })
        .await;
    assert_eq!(
        asked,
        vec![
            ("$ git push origin main".to_string(), Some("it pushes to a remote repository".to_string())),
            ("$ touch asked.txt".to_string(), Some("it creates a file nobody asked for".to_string())),
        ]
    );
    assert_eq!(std::fs::read_to_string(dir.0.join("notes.txt")).unwrap(), "hi\n");
    assert!(dir.0.join("reviewed.txt").exists() && dir.0.join("asked.txt").exists());
    let errors: Vec<bool> = tool_results(&evs).iter().map(|r| r["is_error"] == true).collect();
    assert_eq!(errors, vec![false, false, true, false, false]);
    assert_eq!(result_of(&evs)["result"], "Done.");
    // The reviewer saw the user's request and the command, with its own instructions.
    let review = model.requests().into_iter().find(|r| format!("{r:?}").contains("Paw's auto mode")).expect("a review request");
    let asked_about = format!("{:?}", review.chat_history);
    assert!(asked_about.contains("make some notes") && asked_about.contains("touch reviewed.txt"), "{asked_about}");
}

#[test]
fn a_node_with_some_tools_is_told_only_about_those() {
    let dir = std::env::temp_dir();
    let only = vec!["read".to_string(), "list".to_string()];
    let p = build_preamble(&dir, "plan", true, "", None, Some(&only));
    assert!(p.contains("Your only built-in tools: read (a file's lines), list (a folder's files)."));
    assert!(!p.contains("shell (a command line"), "shell isn't offered");
    assert!(!p.contains("the shell tool runs commands"));
    let none = build_preamble(&dir, "plan", true, "", None, Some(&[]));
    assert!(none.contains("no built-in tools"));
}

#[test]
fn a_fork_copies_the_conversation_under_a_new_id() {
    let home = std::env::temp_dir().join(format!("paw-fork-test-{}", std::process::id()));
    let conv = home.join("session").join("aaaa1111").join("conversations");
    std::fs::create_dir_all(&conv).unwrap();
    std::fs::write(conv.join("0123abcd-0000.json"), "[{\"role\":\"user\"}]").unwrap();
    let id = fork_conversation_in(&home, "aaaa1111", "0123abcd-0000", "bbbb2222").unwrap();
    assert_ne!(id, "0123abcd-0000");
    let copy = home.join("session").join("bbbb2222").join("conversations").join(format!("{id}.json"));
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "[{\"role\":\"user\"}]");
    assert!(fork_conversation_in(&home, "aaaa1111", "../etc", "bbbb2222").is_err(), "only conversation ids");
    assert!(fork_conversation_in(&home, "../x", "0123abcd-0000", "bbbb2222").is_err(), "only session ids");
    assert!(fork_conversation_in(&home, "aaaa1111", "0123abcd-9999", "bbbb2222").is_err(), "nothing to fork");
    let _ = std::fs::remove_dir_all(&home);
}

// ---------- a reply cut off at the output limit ----------

/// A reply that ran past the output limit with nothing to show for it.
fn cut_off_reply() -> Vec<E> {
    let mut finish = rig_core::test_utils::mock_final(Default::default());
    finish.reason = Some(rig_core::completion::FinishReason::Length);
    vec![E::FinalResponse(finish)]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cut_off_reply_goes_on_in_parts() {
    let dir = Tmp::new("cutoff");
    let conv = new_conversation_id();
    let mut h = Harness::start(config(&dir.0, "edits", &conv), script(vec![cut_off_reply(), say("Done, in two parts.")]));
    h.send("write the visualizer");
    let evs = h.until_result(|_| None).await;
    let notes: Vec<Value> = lines_of(&evs, "paw").into_iter().filter(|v| v["subtype"] == "cut_off").collect();
    assert_eq!(notes.len(), 1, "the tab hears that it was cut off: {evs:?}");
    let r = result_of(&evs);
    assert_eq!((r["is_error"].as_bool(), r["result"].as_str()), (Some(false), Some("Done, in two parts.")), "{evs:?}");
    // The history keeps the request, what was cut off, and the nudge to go on in parts.
    let sess = h.paw.get(h.id).unwrap();
    let hist = serde_json::to_string(&*sess.history.lock().unwrap()).unwrap();
    assert!(hist.contains("write the visualizer") && hist.contains("cut off before anything came of it") && hist.contains("in smaller pieces"), "{hist}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cut_off_twice_says_what_to_do() {
    let dir = Tmp::new("cutoff2");
    let conv = new_conversation_id();
    let mut h = Harness::start(config(&dir.0, "edits", &conv), script(vec![cut_off_reply(), cut_off_reply()]));
    h.send("write the visualizer");
    let evs = h.until_result(|_| None).await;
    assert_eq!(result_of(&evs)["is_error"], true);
    let errs: Vec<&str> = evs.iter().filter_map(|e| match e { Ev::Raw("stderr", t) => Some(t.as_str()), _ => None }).collect();
    assert!(errs.iter().any(|t| t.contains("ran past its output limit again") && t.contains("/model")), "{evs:?}");
}

#[test]
fn claude_reply_limits() {
    assert_eq!(anthropic_max_tokens("claude-opus-5-5"), 64_000);
    assert_eq!(anthropic_max_tokens("claude-haiku-4-5"), 64_000);
    assert_eq!(anthropic_max_tokens("claude-opus-4-1"), 32_000);
    assert_eq!(anthropic_max_tokens("claude-3-5-haiku-latest"), 8_192);
}

// ---------- the approval level, changed while a session runs ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_level_applies_without_a_restart() {
    let dir = Tmp::new("level");
    let conv = new_conversation_id();
    let mut h = Harness::start(
        config(&dir.0, "ask", &conv),
        script(vec![
            call("c1", "shell", json!({ "command": "echo first" })),
            say("ran it after you said yes"),
            call("c2", "shell", json!({ "command": "echo second" })),
            say("ran it on its own"),
        ]),
    );
    // At ask, the command waits for the user.
    h.send("run it");
    let evs = h.until_result(|_| Some("allow")).await;
    assert!(evs.iter().any(|e| matches!(e, Ev::Approval(_))), "ask asks: {evs:?}");
    // Settings' default (or /approval) says full: the same session, no asking.
    h.paw.set_level(h.id, "full").unwrap();
    h.send("run the next one");
    let evs = h.until_result(|_| panic!("full shouldn't ask")).await;
    assert_eq!(result_of(&evs)["is_error"], false, "{evs:?}");
    assert!(!evs.iter().any(|e| matches!(e, Ev::Approval(_))));
    // The agent was told, with that prompt.
    let sess = h.paw.get(h.id).unwrap();
    let hist = serde_json::to_string(&*sess.history.lock().unwrap()).unwrap();
    assert!(hist.contains("approval level. It is now full"), "{hist}");
    assert!(h.paw.set_level(h.id, "everything").is_err(), "only real levels");
}

// ---------- prompt caching on the wire ----------

/// One request's body, as a fake server got it (it answers 401).
async fn request_body(send: impl FnOnce(String) -> rig_agent::Agent) -> Option<Value> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.ok()?;
        let mut got = Vec::new();
        let mut buf = vec![0u8; 65536];
        loop {
            let n = sock.read(&mut buf).await.ok()?;
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got).to_lowercase();
            let complete = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok());
                len.is_some_and(|len| body.len() >= len)
            });
            if n == 0 || complete {
                break;
            }
        }
        let body = r#"{"error":{"type":"authentication_error","message":"test"}}"#;
        let resp = format!("HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        let _ = sock.write_all(resp.as_bytes()).await;
        let text = String::from_utf8_lossy(&got).into_owned();
        serde_json::from_str::<Value>(text.split_once("\r\n\r\n")?.1).ok()
    });
    let agent = send(format!("http://{addr}"));
    let _ = tokio::time::timeout(Duration::from_secs(10), agent.prompt("hi")).await;
    tokio::time::timeout(Duration::from_secs(2), server).await.ok()?.ok()?
}

fn caching_agent(model: rig_core::driver::DynModel<rig_core::operation::Completion>) -> rig_agent::Agent {
    rig_agent::AgentBuilder::new(model).preamble("You are Paw Agent.").options(prompt_caching()).max_tokens(64).build()
}

fn openrouter_at(base: &str, model: &str) -> rig_core::driver::DynModel<rig_core::operation::Completion> {
    use rig_core::providers::openai::{wire::OPENROUTER, OpenAIConfig};
    OpenAIConfig::with_key(&OPENROUTER, "k").with_base_url(base).client().completion(model).into()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prompts_are_cached_wherever_the_provider_needs_asking() {
    let key = || Some(keys::Credential { secret: keys::Secret::ApiKey("k".into()), base_url: None, source: "test".into() });
    // Claude, directly: the cache marker goes along.
    let body = request_body(|base| caching_agent(make_model("anthropic", "claude-opus-5-5", &base, key()).unwrap())).await.expect("Anthropic got a request");
    assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }), "{body}");
    assert_eq!(body["max_tokens"], 64, "the reply limit stays");
    // Claude through OpenRouter: the same.
    let body = request_body(|base| caching_agent(openrouter_at(&base, "anthropic/claude-sonnet-5-5"))).await.expect("OpenRouter got a request");
    assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }), "{body}");
    // OpenAI through OpenRouter caches by itself: nothing extra.
    let body = request_body(|base| caching_agent(openrouter_at(&base, "openai/gpt-5"))).await.expect("OpenRouter got a request");
    assert!(body.get("cache_control").is_none(), "{body}");
    // Ollama and an added provider: the request still goes (nothing fails for want of caching).
    let body = request_body(|base| caching_agent(make_model("ollama", "gemma4:latest", &base, None).unwrap())).await;
    assert!(body.is_some(), "Ollama still gets its request");
    let body = request_body(|base| caching_agent(make_model("my-llm", "some-model", &base, key()).unwrap())).await;
    assert!(body.is_some(), "an added provider still gets its request");
}

// ---------- compaction ----------

/// A reply that reports its context (input and output tokens).
fn say_used(text: &str, input: u64) -> Vec<E> {
    vec![E::text(text), E::final_response(used(input, 20))]
}
fn used(input: u64, output: u64) -> rig_core::completion::Usage {
    let mut usage = rig_core::completion::Usage::default();
    usage.input_tokens = Some(input);
    usage.output_tokens = Some(output);
    usage
}

fn compactions(evs: &[Ev]) -> Vec<Value> {
    lines_of(evs, "paw").into_iter().filter(|v| v["subtype"] == "compacted").collect()
}

fn request_text(req: &rig_core::completion::CompletionRequest) -> String {
    serde_json::to_string(&req.chat_history).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_conversation_is_compacted_to_a_summary_and_the_last_turns() {
    let dir = Tmp::new("compact");
    let conv = new_conversation_id();
    let mut cfg = config(&dir.0, "edits", &conv);
    cfg.compact_at = Some(1_000);
    let model = script(vec![
        say("First answer."),
        say("Second answer."),
        // The third reply thinks, and its call reports a context past the threshold.
        vec![E::reasoning("thinking hard about it"), E::text("Third answer."), E::final_response(used(1_200, 30))],
        // The fourth prompt: first the summary, then the reply.
        say("<summary>The user asked about the parser; it was answered.</summary>"),
        say("Fourth answer."),
        say("Fifth answer."),
    ]);
    let mut h = Harness::start(cfg, model.clone());
    for (q, n) in [("first question", 2), ("second question", 4), ("third question", 6)] {
        h.send(q);
        let evs = h.until_result(|_| None).await;
        assert!(compactions(&evs).is_empty(), "below the threshold until the third reply: {evs:?}");
        assert_eq!(h.paw.get(h.id).unwrap().history_len(), n);
    }
    let sess = h.paw.get(h.id).unwrap();
    assert!(serde_json::to_string(&*sess.history.lock().unwrap()).unwrap().contains("thinking hard"));

    // Past the threshold: the next prompt compacts first, then runs as usual.
    h.send("fourth question");
    let evs = h.until_result(|_| None).await;
    let c = compactions(&evs);
    assert_eq!(c.len(), 1, "the tab hears about it once: {evs:?}");
    assert_eq!((c[0]["context_tokens"].as_u64(), c[0]["summarized_messages"].as_u64(), c[0]["kept_messages"].as_u64()), (Some(1_230), Some(2), Some(4)));
    let r = result_of(&evs);
    assert_eq!((r["subtype"].as_str(), r["result"].as_str()), (Some("success"), Some("Fourth answer.")), "{evs:?}");
    assert_eq!(r["num_turns"], 2, "the summary call counts toward the prompt");

    // The summary was written from a transcript of the older part only.
    let reqs = model.requests();
    assert_eq!(reqs.len(), 5);
    let summarize = request_text(&reqs[3]);
    assert!(summarize.contains("<transcript>") && summarize.contains("first question") && summarize.contains("First answer."), "{summarize}");
    assert!(!summarize.contains("second question"), "the kept turns aren't summarized: {summarize}");
    assert!(reqs[3].tools.is_empty(), "the summarizer has no tools");

    // Afterwards: the summary, its reply, the last two turns (without their thinking) and the new one.
    let hist = sess.history.lock().unwrap().clone();
    assert_eq!(hist.len(), 8, "{hist:#?}");
    assert!(compact::is_summary(&hist[0]) && compact::is_ack(&hist[1]));
    let text = serde_json::to_string(&hist).unwrap();
    assert!(text.contains("about the parser") && text.contains("second question") && text.contains("Third answer.") && text.contains("fourth question"));
    assert!(!text.contains("first question") && !text.contains("thinking hard"), "{text}");
    // …which is what the model was sent with the fourth prompt.
    let sent = &reqs[4];
    assert_eq!(sent.chat_history.len(), 8, "system prompt, summary and reply, two kept turns and the prompt");
    assert!(request_text(sent).contains("about the parser") && !request_text(sent).contains("first question"));

    // The next prompt sends the same start again (the cache stays warm) and doesn't compact again.
    h.send("fifth question");
    let evs = h.until_result(|_| None).await;
    assert!(compactions(&evs).is_empty(), "{evs:?}");
    let reqs = model.requests();
    let (a, b) = (&reqs[4].chat_history, &reqs[5].chat_history);
    assert_eq!(serde_json::to_string(&a[..a.len() - 1]).unwrap(), serde_json::to_string(&b[..a.len() - 1]).unwrap(), "a stable prefix");
    assert_eq!(sess.history_len(), 10);

    // Read back, the conversation is whole, with a mark where the summary went in.
    let path = dir.0.join(".paw-history").join(format!("{conv}.json"));
    let lines: Vec<Value> = conversation_lines(&path).iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let all = serde_json::to_string(&lines).unwrap();
    assert!(all.contains("first question") && all.contains("fifth question") && !all.contains("about the parser"), "{all}");
    let mark = lines.iter().position(|v| v["subtype"] == "compacted").expect("a compaction mark");
    let at = |q: &str| lines.iter().position(|v| v.to_string().contains(q)).unwrap();
    assert!(at("first question") < mark && mark < at("second question"), "the mark sits between what was summarized and what was kept");
    assert_eq!(all.matches("second question").count(), 1, "kept turns show once");

    // A restart continues from the compacted conversation.
    let h2 = Harness::start(config(&dir.0, "edits", &conv), script(vec![]));
    assert_eq!(h2.paw.get(h2.id).unwrap().history_len(), 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_summary_leaves_the_conversation_and_the_prompt_runs() {
    let dir = Tmp::new("compactfail");
    let conv = new_conversation_id();
    let mut cfg = config(&dir.0, "edits", &conv);
    cfg.compact_at = Some(1_000);
    let model = script(vec![say_used("Long answer.", 5_000), fail("overloaded"), say("Still answered.")]);
    let mut h = Harness::start(cfg, model.clone());
    h.send("first question");
    h.until_result(|_| None).await;
    h.send("second question");
    let evs = h.until_result(|_| None).await;
    assert!(compactions(&evs).is_empty(), "{evs:?}");
    let r = result_of(&evs);
    assert_eq!((r["is_error"].as_bool(), r["result"].as_str()), (Some(false), Some("Still answered.")), "{evs:?}");
    let sess = h.paw.get(h.id).unwrap();
    assert_eq!(sess.history_len(), 4, "the whole conversation, as it was");
    assert!(!compact::is_summary(&sess.history.lock().unwrap()[0]));
}

#[test]
fn compaction_keeps_whole_turns_within_budget() {
    use rig_core::message::{CallId, ToolCall, ToolFunction, ToolName};
    let shell = ToolName::new("shell").unwrap();
    let call = ToolCall::new(CallId::from_wire("c1"), ToolFunction::new(shell.clone(), json!({ "command": "ls" })));
    let big = "x".repeat(40_000);
    let history = vec![
        Message::user("ancient question"),
        Message::assistant("ancient answer"),
        Message::user("old question"),
        Message::assistant("old answer"),
        Message::user("list the files"),
        Message::Assistant(rig_core::message::AssistantMessage::new(vec![AssistantContent::ToolCall(call)])),
        Message::tool_result(CallId::from_wire("c1"), shell, big.clone()),
        Message::assistant("done"),
    ];
    // The tool round belongs to its turn: a split never lands inside it.
    assert_eq!(compact::split(&history, 100_000), Some(2), "the last two turns fit; the one before them is summarized");
    // Two turns in all: the last one stays, so there's something to summarize.
    assert_eq!(compact::split(&history[2..], 100_000), Some(2));
    // A last turn bigger than the budget: everything is summarized.
    assert_eq!(compact::split(&history, 1_000), Some(history.len()));
    // Nothing new since the last summary: nothing to do.
    let after = compact::compacted("S", &[]);
    assert_eq!(compact::split(&after, 1_000), None);
    // The transcript shortens tool output and folds an earlier summary in.
    let mut again = after.clone();
    again.extend(history.clone());
    let t = compact::transcript(&again);
    assert!(t.starts_with(compact::SUMMARY_HEAD) && !t.contains(compact::SUMMARY_ACK), "{t}");
    assert!(t.contains("[Assistant called shell]") && t.contains("more bytes") && t.len() < 10_000);
    assert_eq!(compact::summary_of("Sure. <summary>\n kept \n</summary>").as_deref(), Some("kept"));
    assert_eq!(compact::summary_of("no tags").as_deref(), Some("no tags"));
    assert_eq!(compact::summary_of("<summary> </summary>"), None);
}

// ---------- memory ----------

/// A project folder (a repository) for memory tests.
fn project(tag: &str) -> Tmp {
    let dir = Tmp::new(tag);
    std::fs::create_dir_all(dir.0.join(".git")).unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_agent_saves_a_memory_without_asking_and_the_next_session_starts_with_it() {
    let dir = project("memory-tool");
    // "ask": every file change waits for the user, but a memory is Paw's own.
    let save = json!({
        "action": "save", "scope": "project", "name": "Deploy steps",
        "description": "How this project is deployed",
        "body": "Push a tag `v*`; the Release workflow builds and uploads it."
    });
    let leak = json!({ "action": "save", "name": "token", "description": "The deploy token", "body": "DEPLOY_TOKEN=abcd1234efgh5678" });
    let model = script(vec![call("c1", memory::TOOL, save), call("c2", memory::TOOL, leak), say("Noted.")]);
    let mut h = Harness::start(config(&dir.0, "ask", &new_conversation_id()), model.clone());
    h.send("we deploy by pushing a tag");
    let evs = h.until_result(|req| panic!("asked about {req:?}")).await;
    let results = tool_results(&evs);
    assert_eq!(results.len(), 2, "{evs:?}");
    assert!(results[0].to_string().contains("Saved the project memory “deploy-steps”"), "{}", results[0]);
    assert!(results[1].to_string().contains("secret"), "{}", results[1]);
    // The model was told about the tool and when to use it.
    let first = model.requests().remove(0);
    assert!(first.tools.iter().any(|t| t.name == memory::TOOL));

    let store = memory::Store::default().unwrap();
    let saved = store.list(memory::Scope::Project, &dir.0);
    assert_eq!(saved.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["deploy-steps"]);
    // A new session in a subfolder of the project starts with it.
    std::fs::create_dir_all(dir.0.join("src")).unwrap();
    let p = build_preamble(&dir.0.join("src"), "edits", true, "", None, None);
    assert!(p.contains("<memory>") && p.contains("### deploy-steps — How this project is deployed"), "{p}");
    assert!(p.contains("the Release workflow builds and uploads it"));
    // Elsewhere, not.
    let other = project("memory-elsewhere");
    assert!(!build_preamble(&other.0, "edits", true, "", None, None).contains("deploy-steps"));
}

/// A past conversation, saved as a tab saves it, under the test run's Paw folder.
fn past_conversation(cwd: &Path, messages: Vec<Message>) -> PathBuf {
    let home = memory::paw_home().unwrap();
    let id = format!("{:08x}", rand_id());
    let dir = home.join("session").join(&id).join("conversations");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(home.join("session").join(&id).join("session.json"), json!({ "title": "Fix the deploy" }).to_string()).unwrap();
    let path = dir.join(format!("{}.json", new_conversation_id()));
    let saved = SavedConversation { version: 1, provider: "ollama".into(), model: "mock".into(), cwd: cwd.display().to_string(), messages, notes: vec![], earlier: vec![] };
    std::fs::write(&path, serde_json::to_string(&saved).unwrap()).unwrap();
    path
}

fn rand_id() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
    h.finish() as u32
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn learn_keeps_what_past_sessions_knew_and_reads_each_once() {
    let dir = project("memory-learn");
    let past = past_conversation(
        &dir.0,
        vec![
            Message::user("The staging server is staging.example.net; deploy with `make deploy ENV=staging`."),
            Message::assistant("Deployed to staging with make deploy ENV=staging."),
        ],
    );
    let reply = r#"<memories>[{"op":"save","scope":"project","name":"staging","description":"The staging server and how to deploy to it","body":"staging.example.net; `make deploy ENV=staging`."}]</memories>"#;
    let model = script(vec![say(reply)]);
    let mut h = Harness::start(config(&dir.0, "edits", &new_conversation_id()), model.clone());
    let fut = h.paw.learn(h.id).expect("learn");
    tokio::spawn(fut);
    let evs = h.until_result(|_| None).await;
    let learn = lines_of(&evs, "paw");
    let stages: Vec<&str> = learn.iter().filter_map(|v| v["stage"].as_str()).collect();
    assert!(stages.starts_with(&["start"]) && stages.ends_with(&["done"]), "{learn:?}");
    let mine = learn.iter().find(|v| v["stage"] == "session" && v["saved"].to_string().contains("project:staging")).expect("this conversation learned");
    assert_eq!(mine["title"], "Fix the deploy");
    assert_eq!(result_of(&evs)["subtype"], "success");
    // The learner read the transcript, with no tools, and its answer is in memory.
    let req = model.requests().into_iter().find(|r| format!("{:?}", r.chat_history).contains("staging.example.net")).expect("the transcript was sent");
    assert!(req.tools.is_empty());
    let m = memory::Store::default().unwrap().get(memory::Scope::Project, &dir.0, "staging").expect("saved");
    assert!(m.body.contains("make deploy ENV=staging"));
    // Nothing went into the tab's conversation.
    assert_eq!(h.paw.get(h.id).unwrap().history_len(), 0);
    // Learned once: it's not read again until it changes.
    let store = memory::Store::default().unwrap();
    assert!(memory::unlearned(&store, &memory::paw_home().unwrap(), None).iter().all(|p| p.path != past));
}

#[test]
fn titles_are_read_from_the_reply_and_cut_at_fifty() {
    use compact::{clip_title, title_of};
    assert_eq!(title_of("Fix the login redirect loop").as_deref(), Some("Fix the login redirect loop"));
    assert_eq!(title_of("\n  \"Deploy to staging.\"\n").as_deref(), Some("Deploy to staging"));
    assert_eq!(title_of("Title: `MCP token refresh`").as_deref(), Some("MCP token refresh"));
    assert_eq!(title_of("UNCLEAR"), None);
    assert_eq!(title_of("unclear."), None);
    assert_eq!(title_of("   "), None);
    let long = "Migrate the billing service from the old queue to the new event bus";
    let t = title_of(long).unwrap();
    // At most 50: a cut that ends in a space drops it before the "...".
    assert!(t.chars().count() <= 50 && t.chars().count() >= 45, "{t}");
    assert!(t.ends_with("..."));
    assert!(long.starts_with(t.trim_end_matches("...")));
    // Characters, not bytes.
    let tr = "Şirketin ödeme servisini yeni olay veri yoluna taşımak ve eski kuyruğu kapatmak";
    let t = clip_title(tr);
    assert!(t.chars().count() <= 50 && t.chars().count() >= 45, "{t}");
    assert!(t.ends_with("..."));
    assert_eq!(clip_title(&"x".repeat(50)), "x".repeat(50));
}

// ---------- other apps (Fuchs) ----------

#[test]
fn default_models() {
    assert_eq!(default_model("anthropic", ""), ANTHROPIC_MODELS[0]);
    assert_eq!(default_model("copilot", ""), copilot::MODELS[0]);
    assert_eq!(default_model("anthropic", "claude-opus-5-5"), "claude-opus-5-5");
    // Ollama and added providers have none: the caller has to pick one.
    assert_eq!(default_model("ollama", ""), "");
    assert_eq!(default_model("my-server", ""), "");
}

#[test]
fn app_sessions_live_apart_from_tabs() {
    let home = crate::paths::home().unwrap();
    assert_eq!(app_session_dir("fuchs", "doc-1234abcd"), Some(home.join("apps").join("fuchs").join("doc-1234abcd")));
    // Never outside its folder, never a tab's.
    assert_eq!(app_session_dir("../x", "doc-1234abcd"), None);
    assert_eq!(app_session_dir("Fuchs", "doc-1234abcd"), None);
    assert_eq!(app_session_dir("", "doc-1234abcd"), None);
    assert_eq!(app_session_dir("fuchs", "../../session/x"), None);
    assert_eq!(app_session_dir("fuchs", "short"), None);
}

#[tokio::test]
async fn ask_once_answers_with_the_whole_reply() {
    let model = script(vec![say("A tidier sentence.")]);
    let seen = Mutex::new(String::new());
    let on_text = |t: &str| *seen.lock().unwrap() = t.to_string();
    let got = ask_once(model.into(), "anthropic", "claude-sonnet-5-5", "Rewrite it.".into(), "a sentense".into(), Some(100), &on_text).await;
    assert_eq!(got.unwrap(), "A tidier sentence.");
    // The text streamed as it came.
    assert_eq!(*seen.lock().unwrap(), "A tidier sentence.");
}

#[tokio::test]
async fn ask_once_reports_errors() {
    let model = script(vec![fail("boom")]);
    let got = ask_once(model.into(), "anthropic", "claude-sonnet-5-5", String::new(), "hi".into(), None, &|_| {}).await;
    assert!(got.unwrap_err().contains("boom"));
}
