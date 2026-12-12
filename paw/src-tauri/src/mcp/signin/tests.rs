use super::*;
use rmcp::transport::auth::InMemoryCredentialStore;
use std::io::BufRead;
use std::path::Path;

/// A remote MCP server that wants a sign-in, the way Meshy's does: 401 with
/// a pointer to its metadata, its own authorization server (registration,
/// a sign-in page that sends the browser straight back, tokens with PKCE),
/// and one tool for a client with the token.
const SERVER_PY: &str = r#"
import json, urllib.parse
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler

class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def base(self): return "http://127.0.0.1:%d" % self.server.server_port
    def empty(self, code, headers={}):
        self.send_response(code)
        for k, v in headers.items(): self.send_header(k, v)
        self.send_header("Content-Length", "0"); self.end_headers()
    def send_json(self, code, obj, headers={}):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        for k, v in headers.items(): self.send_header(k, v)
        self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        u = urllib.parse.urlparse(self.path); q = dict(urllib.parse.parse_qsl(u.query)); b = self.base()
        if u.path.startswith("/.well-known/oauth-protected-resource"):
            return self.send_json(200, {"resource": b + "/mcp", "authorization_servers": [b]})
        if u.path in ("/.well-known/oauth-authorization-server", "/.well-known/openid-configuration"):
            return self.send_json(200, {"issuer": b, "authorization_endpoint": b + "/authorize", "token_endpoint": b + "/token",
                "registration_endpoint": b + "/register", "response_types_supported": ["code"],
                "grant_types_supported": ["authorization_code", "refresh_token"], "code_challenge_methods_supported": ["S256"],
                "token_endpoint_auth_methods_supported": ["none"]})
        if u.path == "/authorize":
            ok = q.get("client_id") == "paw-client" and q.get("code_challenge_method") == "S256" and q.get("code_challenge")
            back = {"state": q.get("state", ""), "iss": b}
            back.update({"code": "c1"} if ok else {"error": "invalid_request"})
            return self.empty(302, {"Location": q["redirect_uri"] + "?" + urllib.parse.urlencode(back)})
        self.empty(405 if u.path == "/mcp" else 404)
    def do_DELETE(self): self.empty(200)
    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode()
        u = urllib.parse.urlparse(self.path); b = self.base()
        if u.path == "/register":
            meta = json.loads(raw)
            return self.send_json(201, {"client_id": "paw-client", "redirect_uris": meta["redirect_uris"], "token_endpoint_auth_method": "none"})
        if u.path == "/token":
            f = dict(urllib.parse.parse_qsl(raw))
            if f.get("grant_type") == "authorization_code" and f.get("code") == "c1" and f.get("code_verifier"):
                return self.send_json(200, {"access_token": "tok-1", "token_type": "Bearer", "expires_in": 3600, "refresh_token": "r1"})
            return self.send_json(400, {"error": "invalid_grant"})
        if u.path != "/mcp":
            return self.empty(404)
        if self.headers.get("Authorization") != "Bearer tok-1":
            return self.empty(401, {"WWW-Authenticate": 'Bearer resource_metadata="%s/.well-known/oauth-protected-resource/mcp"' % b})
        msg = json.loads(raw)
        if "id" not in msg:
            return self.empty(202)
        if msg["method"] == "initialize":
            r = {"protocolVersion": msg["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "meshy-like", "version": "1"}}
            return self.send_json(200, {"jsonrpc": "2.0", "id": msg["id"], "result": r}, {"Mcp-Session-Id": "s1"})
        if msg["method"] == "tools/list":
            tools = [{"name": "text_to_3d", "description": "Make a model", "inputSchema": {"type": "object", "properties": {}}}]
            return self.send_json(200, {"jsonrpc": "2.0", "id": msg["id"], "result": {"tools": tools}})
        self.send_json(200, {"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "no " + msg["method"]}})

s = ThreadingHTTPServer(("127.0.0.1", 0), H)
print(s.server_port, flush=True)
s.serve_forever()
"#;

struct Server {
    child: std::process::Child,
    url: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> Option<Server> {
    let mut child = std::process::Command::new("python3")
        .args(["-c", SERVER_PY])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|_| eprintln!("python3 not found; skipped"))
        .ok()?;
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
    let port: u16 = line.trim().parse().ok()?;
    Some(Server { child, url: format!("http://127.0.0.1:{port}/mcp") })
}

/// The browser: opens the sign-in page and follows it back to Paw.
fn browser(page: &str) -> Result<(), String> {
    let page = page.to_string();
    tokio::spawn(async move { reqwest::Client::new().get(page).send().await.map(|r| r.status()) });
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_that_wants_a_sign_in_gets_one_and_paw_connects_with_its_token() {
    let Some(srv) = start() else { return };
    let url = srv.url.clone();
    assert!(needs_sign_in(&url).await);

    // Without a sign-in, Paw Agent's start-up line says how to get one.
    let server = McpServer { name: "meshy".into(), transport: "http".into(), url: url.clone(), enabled: true, ..Default::default() };
    assert!(applies(&server));
    let setup = crate::mcp::connect_all(&[server], Path::new("/"), None).await;
    assert!(setup.connected.is_empty() && setup.failed[0].contains("wants you to sign in"), "{setup:?}");

    // The sign-in: registration, the browser round trip, the token.
    let store = InMemoryCredentialStore::new();
    sign_in_to("meshy", &url, store.clone(), browser).await.unwrap();
    let saved = store.load().await.unwrap().expect("the sign-in is saved");
    assert_eq!(saved.client_id, "paw-client");

    // Connecting with it.
    use rmcp::ServiceExt;
    let client = authorized(&url, store.clone()).await.unwrap();
    let config = rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig::with_uri(url.clone());
    let service = ().serve(rmcp::transport::StreamableHttpClientTransport::with_client(client, config)).await.unwrap();
    let tools = service.list_all_tools().await.unwrap();
    assert_eq!(tools.iter().map(|t| t.name.to_string()).collect::<Vec<_>>(), ["text_to_3d"]);

    // Nothing saved: sign in again.
    let err = authorized(&url, InMemoryCredentialStore::new()).await.err().unwrap();
    assert!(err.contains("sign in again"), "{err}");
}

#[test]
fn a_sign_in_belongs_to_the_address_and_a_server_with_its_own_token_has_none() {
    assert_eq!(account("https://mcp.meshy.ai/mcp"), account("https://mcp.meshy.ai/mcp/"));
    assert_ne!(account("https://mcp.meshy.ai/mcp"), account("https://other.example/mcp"));
    assert!(account("https://mcp.meshy.ai/mcp").starts_with("mcp-oauth-"));

    let mut s = McpServer { name: "x".into(), transport: "http".into(), url: "https://mcp.meshy.ai/mcp".into(), ..Default::default() };
    assert!(applies(&s));
    s.headers.insert("Authorization".into(), "Bearer abc".into());
    assert!(!applies(&s), "a pasted token");
    let stdio = McpServer { name: "y".into(), transport: "stdio".into(), command: "npx".into(), ..Default::default() };
    assert!(!applies(&stdio));

    assert!(explain("Auth required, when send initialize request", false).unwrap().contains("wants you to sign in"));
    assert!(explain("Auth required", true).unwrap().contains("sign in again"));
    assert!(explain("connection refused", false).is_none());
}
