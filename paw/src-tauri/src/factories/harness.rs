//! Harnesses: what an agent works with in its sandbox on a cluster
//! (`cluster/`). The tools come from a Docker image, pulled from a registry or
//! built in the cluster; besides them a harness says what's done in the project
//! before the agent starts, and which hosts it may reach.
//!
//! A harness has a file of its own (`~/.paw/harnesses/<id>.yaml`), so several
//! factories can use it by name (`harness: node-tools`). A factory, or one of
//! its nodes, can add to a named one (`harness: { use: node-tools, … }`) or
//! write its own in place. Sign-ins (`secrets`) are only ever the factory's: a
//! shared harness doesn't hand your access to everyone who uses it.

use serde::de::{value::MapAccessDeserializer, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use std::path::{Path, PathBuf};

/// The harness that's always there: Paw's own small image (Alpine with bash,
/// git, curl, jq, python3 and ripgrep).
pub const BASIC: &str = "basic";

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields, remote = "Self")]
pub struct Harness {
    /// A harness by its name; the keys here go over what it says.
    #[serde(default, rename = "use", skip_serializing_if = "Option::is_none")]
    pub uses: Option<String>,
    /// The agent: `paw`, the only one so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// A Docker image, pulled from its registry
    /// (`artifactory.example.com/team/node:1.4`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Or an image the cluster builds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<Build>,
    /// Short for `build: { packages }`, on Paw's own image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<Vec<String>>,
    /// A command run in the project before the agent starts (`npm ci`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<String>,
    /// Hosts it may reach over HTTPS (`registry.npmjs.org`, `*.example.com`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub egress: Option<Vec<String>>,
    /// Sign-ins the cluster adds to its requests (`github`), by the names the
    /// operator is set up with. The agent never sees them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Vec<String>>,
}

/// An image to build: a base image with packages and commands, or a Dockerfile.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// The image it starts from; Paw's own when it's left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Packages of that image's Linux (Alpine's, Debian's, Fedora's…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<Vec<String>>,
    /// Commands run in it once they're there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// Or a whole Dockerfile (it can't COPY files of yours: there are none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile: Option<String>,
}

/// `harness: name` or `harness: { … }`.
impl<'de> Deserialize<'de> for Harness {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = Harness;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a harness: its name, or what it has (use, image, build, setup, egress, secrets)")
            }
            fn visit_str<E>(self, name: &str) -> Result<Harness, E> {
                Ok(Harness { uses: Some(name.to_string()), ..Harness::default() })
            }
            fn visit_map<A: MapAccess<'de>>(self, m: A) -> Result<Harness, A::Error> {
                Harness::deserialize(MapAccessDeserializer::new(m))
            }
        }
        d.deserialize_any(Either)
    }
}

impl Serialize for Harness {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.uses {
            Some(name) if *self == (Harness { uses: Some(name.clone()), ..Harness::default() }) => s.serialize_str(name),
            _ => Harness::serialize(self, s),
        }
    }
}

/// Agents a harness may name later: said so, instead of “unknown”.
const NOT_YET: [&str; 2] = ["claude-code", "codex"];

fn word(s: &str, more: &str) -> bool {
    s.len() <= 100 && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || more.contains(c))
}

/// A harness's name: also one in Kubernetes.
pub fn valid_name(s: &str) -> bool {
    word(s, "-") && s.len() <= 50 && !s.ends_with('-')
}

/// `[registry[:port]/]path[:tag][@sha256:…]`, as Docker writes it.
fn image_ok(s: &str) -> bool {
    let (name, digest) = s.split_once('@').map_or((s, None), |(n, d)| (n, Some(d)));
    let tag_at = name.rfind(':').filter(|i| !name[*i..].contains('/'));
    let (path, tag) = tag_at.map_or((name, None), |i| (&name[..i], Some(&name[i + 1..])));
    let parts: Vec<&str> = path.split('/').collect();
    let part = |p: &str| !p.is_empty() && p.starts_with(|c: char| c.is_ascii_alphanumeric()) && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c));
    let host = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c));
    s.len() <= 500
        && parts.iter().enumerate().all(|(i, p)| part(p) || (i == 0 && parts.len() > 1 && host(p)))
        && tag.is_none_or(|t| !t.is_empty() && t.len() <= 128 && t.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)))
        && digest.is_none_or(|d| d.strip_prefix("sha256:").is_some_and(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())))
}

const IMAGE_LIKE: &str = "write it like node:22-alpine or artifactory.example.com/team/tools:1.4, without https://";

impl Build {
    fn check(&self) -> Result<(), String> {
        if self.dockerfile.is_some() && (self.from.is_some() || self.packages.is_some() || self.run.is_some()) {
            return Err("its harness's build has a dockerfile, so from, packages and run go in there.".into());
        }
        if self.dockerfile.as_ref().is_some_and(|d| !d.lines().any(|l| l.trim_start().to_ascii_uppercase().starts_with("FROM "))) {
            return Err("its harness's dockerfile has no FROM line.".into());
        }
        if self.dockerfile.is_none() && self.from.is_none() && self.packages.is_none() && self.run.is_none() {
            return Err("its harness's build is empty: give it from, packages, run or a dockerfile.".into());
        }
        if let Some(f) = self.from.as_ref().filter(|f| !image_ok(f)) {
            return Err(format!("its harness builds from “{f}”, which isn't an image: {IMAGE_LIKE}."));
        }
        if [&self.run, &self.dockerfile].into_iter().flatten().any(|s| s.len() > 20_000) {
            return Err("its harness's build is too long.".into());
        }
        check_packages(self.packages.iter().flatten())
    }

    /// The Dockerfile to build. `base`: Paw's own image. What Paw needs in it
    /// (git, bash) is put in too, unless you wrote the Dockerfile.
    pub fn dockerfile(&self, base: &str) -> String {
        if let Some(d) = &self.dockerfile {
            return format!("{}\n", d.trim_end());
        }
        let mut out = format!("FROM {}\nUSER 0\n", self.from.as_deref().unwrap_or(base));
        let mut p: Vec<&str> = self.packages.iter().flatten().map(String::as_str).collect();
        if self.from.is_some() {
            p.extend(["bash", "git", "ca-certificates"].into_iter().filter(|x| !self.packages.iter().flatten().any(|y| y == x)));
        }
        if !p.is_empty() {
            let p = p.join(" ");
            out.push_str(&format!(
                "RUN if command -v apk >/dev/null; then apk add --no-cache {p}; \\\n\
                 elif command -v apt-get >/dev/null; then apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {p} && rm -rf /var/lib/apt/lists/*; \\\n\
                 elif command -v dnf >/dev/null; then dnf install -y {p} && dnf clean all; \\\n\
                 elif command -v microdnf >/dev/null; then microdnf install -y {p} && microdnf clean all; \\\n\
                 else echo 'This image has none of apk, apt-get and dnf to install packages with.' >&2; exit 1; fi\n"
            ));
        }
        if let Some(r) = self.run.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
            // As a file, so its lines and quotes stay as they are.
            let mut end = "PAW_END".to_string();
            while r.lines().any(|l| l.trim() == end) {
                end.push('_');
            }
            out.push_str(&format!("RUN <<'{end}' bash -eo pipefail\n{r}\n{end}\n"));
        }
        out
    }
}

fn check_packages<'a>(mut names: impl Iterator<Item = &'a String>) -> Result<(), String> {
    match names.find(|p| !word(p, "+-._=~:")) {
        Some(p) => Err(format!("its harness lists “{p}”, which isn't the name of a package.")),
        None => Ok(()),
    }
}

impl Harness {
    /// Where its tools come from; None: it doesn't say.
    pub fn has_source(&self) -> bool {
        self.uses.is_some() || self.image.is_some() || self.build.is_some() || self.packages.is_some()
    }

    /// This one's keys over `base`'s. Where the tools come from (`use`,
    /// `image`, `build`, `packages`) is one thing: one of them replaces them all.
    pub fn over(&self, base: &Harness) -> Harness {
        let tools = if self.has_source() { self } else { base };
        Harness {
            uses: tools.uses.clone(),
            image: tools.image.clone(),
            build: tools.build.clone(),
            packages: tools.packages.clone(),
            agent: self.agent.clone().or_else(|| base.agent.clone()),
            setup: self.setup.clone().or_else(|| base.setup.clone()),
            egress: self.egress.clone().or_else(|| base.egress.clone()),
            secrets: self.secrets.clone().or_else(|| base.secrets.clone()),
        }
    }

    /// With the named one (`use`) filled in. Its hosts and the ones here add up.
    pub fn filled(&self, find: impl Fn(&str) -> Option<Harness>) -> Result<Harness, String> {
        let Some(name) = &self.uses else { return Ok(self.clone()) };
        let named = match find(name) {
            Some(h) => h,
            None if name == BASIC => Harness::default(),
            None => return Err(format!("There's no harness “{name}”.")),
        };
        let mut out = Harness { uses: None, ..self.clone() }.over(&named);
        if let (Some(a), Some(b)) = (&named.egress, &self.egress) {
            let mut all = a.clone();
            all.extend(b.iter().filter(|h| !a.contains(h)).cloned());
            out.egress = Some(all);
        }
        Ok(out)
    }

    /// The image to build, if it's one to build.
    pub fn to_build(&self) -> Option<Build> {
        match (&self.build, &self.packages) {
            (Some(b), _) => Some(b.clone()),
            (None, Some(p)) if !p.is_empty() => Some(Build { packages: Some(p.clone()), ..Build::default() }),
            _ => None,
        }
    }

    pub fn check(&self) -> Result<(), String> {
        match self.agent.as_deref() {
            None | Some("paw") => {}
            Some(a) if NOT_YET.contains(&a) => return Err(format!("its harness names the agent “{a}”, which Paw can't run on a cluster yet. So far it's paw.")),
            Some(a) => return Err(format!("its harness names the agent “{a}”. It has to be paw.")),
        }
        let tools: Vec<&str> = [("use", self.uses.is_some()), ("image", self.image.is_some()), ("build", self.build.is_some()), ("packages", self.packages.is_some())].into_iter().filter(|x| x.1).map(|x| x.0).collect();
        if let [a, b, ..] = tools.as_slice() {
            return Err(format!("its harness has both {a} and {b}: its tools come from one of them. To add packages to an image, write build: {{ from: <image>, packages: […] }}."));
        }
        if let Some(n) = self.uses.as_ref().filter(|n| !valid_name(n)) {
            return Err(format!("its harness “{n}” isn't a name: use lower-case letters, digits and -."));
        }
        if let Some(i) = self.image.as_ref().filter(|i| !image_ok(i)) {
            return Err(format!("its harness's image “{i}” can't be read: {IMAGE_LIKE}."));
        }
        if let Some(b) = &self.build {
            b.check()?;
        }
        check_packages(self.packages.iter().flatten())?;
        if self.setup.as_ref().is_some_and(|s| s.len() > 20_000) {
            return Err("its harness's setup is too long: put it in a script in the project.".into());
        }
        for h in self.egress.iter().flatten() {
            let name = h.strip_prefix("*.").unwrap_or(h);
            if !name.contains('.') || name.split('.').any(|part| !word(part, "-") || part.ends_with('-')) {
                return Err(format!("its harness's egress lists “{h}”: write a host's name (api.example.com, *.example.com), without https:// or a path."));
            }
        }
        if let Some(s) = self.secrets.iter().flatten().find(|s| !word(s, "-_")) {
            return Err(format!("its harness's secrets list “{s}”: write the name the cluster knows it by (github), never the secret itself."));
        }
        Ok(())
    }
}

// ---------- harnesses with a file of their own ----------

/// `~/.paw/harnesses/<id>.yaml`, and `spec` of a `Harness` in the cluster.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Named {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<Build>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub egress: Option<Vec<String>>,
}

impl Named {
    pub fn harness(&self) -> Harness {
        Harness { agent: self.agent.clone(), image: self.image.clone(), build: self.build.clone(), packages: self.packages.clone(), setup: self.setup.clone(), egress: self.egress.clone(), ..Harness::default() }
    }

    pub fn check(&self) -> Result<(), String> {
        let h = self.harness();
        // The messages speak of a factory's: here it's the harness itself.
        h.check().map_err(|e| e.replacen("its harness's ", "its ", 1).replacen("its harness ", "it ", 1))?;
        if !h.has_source() {
            return Err("It says nothing about its tools: give it an image, or a build.".into());
        }
        Ok(())
    }
}

/// Read and check a harness file's text.
pub fn parse(text: &str) -> Result<Named, String> {
    let n: Named = serde_yaml::from_str(text).map_err(|e| {
        let e = e.to_string();
        if e.contains("unknown field `secrets`") {
            "Sign-ins belong to the factory that uses the harness, not to the harness: harness: { use: <this one>, secrets: [github] }.".into()
        } else {
            e
        }
    })?;
    n.check()?;
    Ok(n)
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub id: String,
    pub path: PathBuf,
    pub harness: Option<Named>,
    pub error: Option<String>,
    /// When its file was last changed (ms).
    pub modified: u64,
}

pub fn dir() -> Option<PathBuf> {
    crate::paths::home().map(|h| h.join("harnesses"))
}

/// Every harness file, by name.
pub fn load_all(dir: &Path) -> Vec<Found> {
    let mut out: Vec<Found> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension()?.to_str()?;
            if ext != "yaml" && ext != "yml" {
                return None;
            }
            let id = path.file_stem()?.to_str()?.to_string();
            let got = if !valid_name(&id) {
                Err(format!("“{id}” can't be a harness's name: rename its file to lower-case letters, digits and -."))
            } else if id == BASIC {
                Err("“basic” is Paw's own harness: give yours another name.".into())
            } else {
                std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse(&t))
            };
            let (harness, error) = match got {
                Ok(h) => (Some(h), None),
                Err(e) => (None, Some(e)),
            };
            Some(Found { id, modified: super::modified(&path), path, harness, error })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The file a new harness starts from.
pub fn template(name: &str) -> String {
    format!(
        r#"# A harness: the tools of factories that run on Substrate. Use it in one with
#   harness: <this file's name>
# Docs: https://github.com/reevik/Paw/blob/main/docs/harnesses.md
name: {}
description: What it has.

# An image the cluster builds: packages (of the image's own Linux) and commands on top of another image.
build:
  from: node:22-alpine
  packages: [github-cli]
  # run: npm install -g pnpm

# Or one it pulls:
# image: artifactory.example.com/team/tools:1.4

# egress: [registry.npmjs.org]   # hosts it may reach over HTTPS
# setup: npm ci                  # run in the project before the agent starts
"#,
        serde_json::Value::from(name)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(yaml: &str) -> Harness {
        serde_yaml::from_str(yaml).unwrap()
    }

    #[test]
    fn a_harness_is_a_name_or_what_it_has() {
        let h = read("node-tools");
        assert_eq!(h.uses.as_deref(), Some("node-tools"));
        assert_eq!(serde_json::to_value(&h).unwrap(), "node-tools", "written as it was read");
        let h = read("{ use: node-tools, secrets: [github] }");
        assert_eq!(serde_json::to_value(&h).unwrap(), serde_json::json!({ "use": "node-tools", "secrets": ["github"] }));
        assert_eq!(serde_json::from_value::<Harness>(serde_json::to_value(&h).unwrap()).unwrap(), h);
        let wrong = |y: &str| serde_yaml::from_str::<Harness>(y).map_err(|e| e.to_string()).and_then(|h| h.check()).unwrap_err();
        assert!(wrong("{ imge: x }").contains("unknown field"));
        assert!(wrong("[a]").contains("a harness: its name"));
        assert!(wrong("{ image: a, build: { run: x } }").contains("both image and build"));
        assert!(wrong("Node Tools").contains("isn't a name"));
        assert!(wrong("{ image: https://x.com/a }").contains("without https://"));
        assert!(wrong("{ build: {} }").contains("empty"));
        assert!(wrong("{ build: { dockerfile: 'RUN x' } }").contains("no FROM"));
        assert!(wrong("{ build: { dockerfile: 'FROM a', run: x } }").contains("go in there"));
        assert!(wrong("{ build: { from: a, packages: ['x; rm'] } }").contains("name of a package"));
    }

    #[test]
    fn images_as_docker_writes_them() {
        for ok in ["node", "node:22-alpine", "library/node", "localhost:5001/paw-node", "artifactory.example.com/team/tools:1.4", "ghcr.io/a/b_c@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"] {
            assert!(image_ok(ok), "{ok}");
        }
        for no in ["", "a b", "Node", "node:", "x/", "/x", "a@sha256:12", "a\nRUN b", "https://a/b", "node:22 AS x"] {
            assert!(!image_ok(no), "{no}");
        }
    }

    #[test]
    fn where_its_tools_come_from_is_one_thing() {
        let base = read("{ use: node-tools, setup: npm ci, secrets: [github] }");
        let h = read("{ image: 'python:3' }").over(&base);
        assert_eq!((h.uses, h.image.as_deref(), h.setup.as_deref()), (None, Some("python:3"), Some("npm ci")));
        let h = read("{ setup: '' }").over(&base);
        assert_eq!((h.uses.as_deref(), h.setup.as_deref()), (Some("node-tools"), Some("")));
        // The named one under it; the hosts of both.
        let named = parse("name: Node\nimage: node:22\nsetup: npm ci\negress: [registry.npmjs.org]\n").unwrap();
        let find = |n: &str| (n == "node-tools").then(|| named.harness());
        let h = read("{ use: node-tools, egress: [api.example.com], secrets: [github] }").filled(find).unwrap();
        assert_eq!((h.uses, h.image.as_deref(), h.setup.as_deref()), (None, Some("node:22"), Some("npm ci")));
        assert_eq!(h.egress.unwrap(), ["registry.npmjs.org", "api.example.com"]);
        assert!(read("other").filled(find).unwrap_err().contains("no harness “other”"));
        assert_eq!(read(BASIC).filled(find).unwrap(), Harness::default());
    }

    #[test]
    fn a_file_of_its_own_has_tools_and_no_sign_ins() {
        assert!(parse("image: node:22\n").is_ok());
        assert_eq!(parse(&template("My: \"tools\"")).unwrap().name, "My: \"tools\"");
        assert!(parse("name: X\n").unwrap_err().contains("nothing about its tools"));
        assert!(parse("image: node:22\nsecrets: [github]\n").unwrap_err().contains("belong to the factory"));
        assert!(parse("image: 'no de'\n").unwrap_err().starts_with("its image “no de”"));
    }

    #[test]
    fn a_build_as_a_dockerfile() {
        let b = |y: &str| serde_yaml::from_str::<Build>(y).unwrap().dockerfile("paw/base");
        assert!(b("packages: [github-cli]").starts_with("FROM paw/base\nUSER 0\nRUN if command -v apk >/dev/null; then apk add --no-cache github-cli; "));
        let d = b("from: node:22\npackages: [git]\nrun: |\n  npm i -g pnpm\n  echo \"$HOME\"\n");
        assert!(d.starts_with("FROM node:22\n"));
        assert!(d.contains("--no-install-recommends git bash ca-certificates &&"), "{d}");
        assert!(d.ends_with("RUN <<'PAW_END' bash -eo pipefail\nnpm i -g pnpm\necho \"$HOME\"\nPAW_END\n"));
        assert_eq!(b("dockerfile: |\n  FROM x\n  RUN y\n"), "FROM x\nRUN y\n");
        assert!(b("run: \"a\\nPAW_END\\nb\"").ends_with("a\nPAW_END\nb\nPAW_END_\n"));
        assert_eq!(read("{ packages: [a] }").to_build().unwrap().packages.unwrap(), ["a"]);
        assert_eq!(read("{ image: x }").to_build(), None);
        assert_eq!(read("{ packages: [] }").to_build(), None);
    }
}
