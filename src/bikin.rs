//! bikinmotion: a catalog of video recipes and a set of skills, read with the account that is
//! signed in for this workspace. The catalog is read through bikinmotion's own tools, one
//! item at a time; its skills are installed with bikinmotion's own updater. Nothing of either
//! is kept by this plugin beyond the installation it runs on.
//!
//! Otake runs the sign-in and puts the token into the requests marked with `auth`.

use otake_plugin_sdk::host::http::Request;
use otake_plugin_sdk::{json, Error, Result, Value};

use crate::{paths, run, text};

const MCP: &str = "https://bikinmotion.id/app/mcp";
const PROTOCOL: &str = "2025-06-18";
const SECTIONS: [&str; 10] = [
    "profiles",
    "visual",
    "edit",
    "hooks",
    "frameworks",
    "structures",
    "presets",
    "effects",
    "captions",
    "shots",
];

/// The conversation with bikinmotion's server, kept while the program runs.
#[derive(Default)]
pub struct Bikin {
    /// The session the server opened, when it keeps one.
    session: Option<String>,
    opened: bool,
    /// What `start_production` handed out: the other tools ask for it.
    handle: Option<String>,
    next: u64,
    /// The last recipe that was read, so that its next part costs no second reading.
    read: Option<(String, String)>,
}

fn no_sign_in() -> Error {
    Error::unavailable(
        "bikinmotion is not signed in for this workspace. An admin opens Settings, Plugins, \
         Motion and chooses Sign in. Work without the bikinmotion catalog meanwhile.",
    )
}

/// The message with the id `id` in an answer, which is JSON or a stream of events.
fn message(body: &str, id: u64) -> Option<Value> {
    if let Ok(one) = serde_json::from_str::<Value>(body) {
        return Some(one);
    }
    body.lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
        .find(|message| message["id"] == json!(id))
}

impl Bikin {
    fn rpc(&mut self, method: &str, params: Value, answered: bool) -> Result<Value> {
        self.next += 1;
        let id = self.next;
        let mut body = json!({"jsonrpc": "2.0", "method": method, "params": params});
        if answered {
            body["id"] = json!(id);
        }
        let mut request = Request::post(MCP)
            .auth()
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", PROTOCOL);
        if let Some(session) = &self.session {
            request = request.header("mcp-session-id", session.clone());
        }
        let response = request.json(&body)?.send().map_err(|_| no_sign_in())?;
        if matches!(response.status, 401 | 403) {
            return Err(no_sign_in());
        }
        if let Some((_, session)) = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("mcp-session-id"))
        {
            self.session = Some(session.clone());
        }
        if !answered {
            return Ok(Value::Null);
        }
        let Some(message) = message(&response.text(), id) else {
            // A session the server forgot: the next call opens a new one.
            self.session = None;
            self.opened = false;
            return Err(Error::unavailable(format!(
                "bikinmotion answered {} with nothing this plugin reads",
                response.status
            )));
        };
        if let Some(error) = message.get("error") {
            return Err(Error::unavailable(format!(
                "bikinmotion refused: {}",
                error["message"].as_str().unwrap_or("no reason given")
            )));
        }
        Ok(message["result"].clone())
    }

    fn open(&mut self) -> Result<()> {
        if self.opened {
            return Ok(());
        }
        self.rpc(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "motion-otake", "version": env!("CARGO_PKG_VERSION")},
            }),
            true,
        )?;
        self.rpc("notifications/initialized", json!({}), false)?;
        self.opened = true;
        Ok(())
    }

    /// One tool of bikinmotion's server, and the text it answers.
    fn tool(&mut self, name: &str, args: Value) -> Result<String> {
        self.open()?;
        let result = self.rpc("tools/call", json!({"name": name, "arguments": args}), true)?;
        let said: Vec<&str> = result["content"]
            .as_array()
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|part| part["text"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        let said = said.join("\n");
        if result["isError"] == json!(true) {
            // A handle that ran out is asked for again with the next call.
            self.handle = None;
            return Err(Error::unavailable(format!("bikinmotion refused: {said}")));
        }
        Ok(said)
    }

    fn handle(&mut self) -> Result<String> {
        if let Some(handle) = &self.handle {
            return Ok(handle.clone());
        }
        let started = self.tool("start_production", json!({}))?;
        let started: Value = serde_json::from_str(&started).unwrap_or(Value::Null);
        let Some(handle) = started["handle"].as_str() else {
            return Err(Error::unavailable(
                "bikinmotion started no production for this account",
            ));
        };
        self.handle = Some(handle.to_owned());
        Ok(handle.to_owned())
    }

    fn section(asked: &str) -> Result<&'static str> {
        let asked = asked.trim().to_ascii_lowercase();
        SECTIONS
            .into_iter()
            .find(|section| *section == asked)
            .ok_or_else(|| {
                Error::invalid(format!(
                    "the catalog's sections are: {}",
                    SECTIONS.join(", ")
                ))
            })
    }

    /// A page of one section of the catalog: ids, names and when to use each.
    pub fn recipes(&mut self, section: &str, query: &str, cursor: &str) -> Result<String> {
        let mut args = json!({"section": Bikin::section(section)?, "handle": self.handle()?});
        if !query.trim().is_empty() {
            args["query"] = json!(query.trim());
        }
        if !cursor.trim().is_empty() {
            args["cursor"] = json!(cursor.trim());
        }
        Ok(text::part(&self.tool("list_recipes", args)?, 1))
    }

    /// One recipe in full, in parts when it is long. Reading one counts against the
    /// account's daily limit, so a further part comes from what was read.
    pub fn recipe(&mut self, section: &str, id: &str, part: usize) -> Result<String> {
        let section = Bikin::section(section)?;
        let key = format!("{section}/{}", id.trim());
        if let Some((known, recipe)) = &self.read {
            if *known == key {
                return Ok(text::part(recipe, part));
            }
        }
        let handle = self.handle()?;
        let recipe = self.tool(
            "get_recipe",
            json!({"section": section, "id": id.trim(), "handle": handle}),
        )?;
        let answer = text::part(&recipe, part);
        self.read = Some((key, recipe));
        Ok(answer)
    }

    /// The command that installs or updates the bikinmotion skills of this account, with
    /// bikinmotion's own updater.
    pub fn update(&mut self) -> Result<std::process::Command> {
        let links = self.tool("get_skills_update", json!({}))?;
        let said: Value = serde_json::from_str(&links).unwrap_or(Value::Null);
        if !said["files"].is_array() {
            return Err(Error::unavailable(format!(
                "bikinmotion offered no skills to this account: {}",
                run::tail(&links, 300)
            )));
        }
        let scratch = paths::scratch()?;
        let offer = scratch.join("bikinmotion-skills.json");
        std::fs::write(&offer, &links)
            .map_err(|e| Error::internal(format!("cannot keep bikinmotion's answer: {e}")))?;
        let mut command = run::command("python3")?;
        command
            .arg("-c")
            .arg(UPDATER)
            .arg(&offer)
            .arg(paths::made(paths::skills("bikinmotion"))?)
            .arg(scratch.join("bikinmotion-setup"));
        Ok(command)
    }
}

/// Runs bikinmotion's updater (`catalog.py update`) with what `get_skills_update` answered.
/// With no bikinmotion skill here yet, or when the installed updater fails, the setup skill is
/// fetched first, checked against its checksum, and its updater is the one that runs.
const UPDATER: &str = r#"
import hashlib, json, os, shutil, subprocess, sys, urllib.request, zipfile

offer_file, dest, work = sys.argv[1], sys.argv[2], sys.argv[3]
offer = open(offer_file, encoding="utf-8").read()
os.remove(offer_file)
info = json.loads(offer)

def update(script):
    return subprocess.run([sys.executable, script, "update", "--dest", dest], input=offer, text=True).returncode

def installed():
    for name in sorted(os.listdir(dest)):
        script = os.path.join(dest, name, "scripts", "catalog.py")
        if os.path.isfile(script):
            return script

def fetched():
    setup = next(f for f in info["files"] if f["name"].endswith("-setup.zip"))
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    archive = os.path.join(work, setup["name"])
    request = urllib.request.Request(setup["download_url"], headers={"User-Agent": "motion-otake"})
    with urllib.request.urlopen(request, timeout=120) as answer, open(archive, "wb") as out:
        shutil.copyfileobj(answer, out)
    if hashlib.sha256(open(archive, "rb").read()).hexdigest() != setup["sha256"]:
        sys.exit("the setup skill does not match its checksum")
    zipfile.ZipFile(archive).extractall(work)
    for folder, _, files in os.walk(work):
        if "catalog.py" in files and os.path.basename(folder) == "scripts":
            return os.path.join(folder, "catalog.py")
    sys.exit("the setup skill has no updater")

script = installed()
code = update(script) if script else 1
if code != 0:
    code = update(fetched())
shutil.rmtree(work, ignore_errors=True)
sys.exit(code)
"#;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use otake_plugin_sdk::host::testing::with_host;

    use super::*;

    #[test]
    fn an_answer_is_read_as_json_or_as_events() {
        let plain = message(r#"{"jsonrpc":"2.0","id":2,"result":{"ok":true}}"#, 2).unwrap();
        assert_eq!(plain["result"]["ok"], true);
        let events = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"n\":1}}\n\n";
        assert_eq!(message(events, 3).unwrap()["result"]["n"], 1);
        assert!(message("<html>", 1).is_none());
    }

    /// A stand-in for bikinmotion's server behind the host: it opens a session, hands out a
    /// handle, and lists recipes for that handle.
    fn server(seen: Rc<RefCell<Vec<Value>>>) -> impl FnMut(&str, Value) -> Result<Value> {
        move |method, params| {
            assert_eq!(method, "http.request");
            assert_eq!(params["url"], MCP);
            assert_eq!(params["auth"], true, "the token is Otake's to put in");
            let asked: Value = serde_json::from_str(params["body"].as_str().unwrap()).unwrap();
            seen.borrow_mut().push(json!({
                "method": asked["method"],
                "tool": asked["params"]["name"],
                "args": asked["params"]["arguments"],
                "session": params["headers"]["mcp-session-id"],
            }));
            let result = match (
                asked["method"].as_str().unwrap(),
                asked["params"]["name"].as_str(),
            ) {
                ("initialize", _) => json!({"protocolVersion": PROTOCOL}),
                ("notifications/initialized", _) => {
                    return Ok(json!({"status": 202, "headers": {}}))
                }
                ("tools/call", Some("start_production")) => {
                    json!({"content": [{"type": "text", "text": "{\"handle\": \"h-1\", \"plan\": \"free\"}"}]})
                }
                ("tools/call", Some("list_recipes")) => {
                    json!({"content": [{"type": "text", "text": "{\"items\": [{\"id\": \"pop\"}]}"}]})
                }
                ("tools/call", Some("get_recipe")) => {
                    json!({"content": [{"type": "text", "text": "{\"id\": \"pop\", \"gist\": \"A pop.\"}"}]})
                }
                other => panic!("not expected: {other:?}"),
            };
            let body = format!(
                "event: message\ndata: {}\n\n",
                json!({"jsonrpc": "2.0", "id": asked["id"], "result": result})
            );
            Ok(json!({
                "status": 200,
                "headers": {"Mcp-Session-Id": "s-1", "content-type": "text/event-stream"},
                "body": body,
            }))
        }
    }

    #[test]
    fn the_catalog_is_read_one_item_at_a_time_with_the_handle() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        with_host(server(seen.clone()), || {
            let mut bikin = Bikin::default();
            let page = bikin.recipes("hooks", "pop", "").expect("a page");
            assert!(page.contains("\"pop\""));
            let recipe = bikin.recipe("hooks", "pop", 1).expect("a recipe");
            assert!(recipe.contains("A pop."));
            // The next part of the same recipe is not read from the server again.
            bikin.recipe("hooks", "pop", 2).expect("from what was read");
            assert!(bikin.recipes("everything", "", "").is_err());
        });
        let seen = seen.borrow();
        let calls: Vec<String> = seen
            .iter()
            .map(|call| {
                call["tool"]
                    .as_str()
                    .or(call["method"].as_str())
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(
            calls,
            [
                "initialize",
                "notifications/initialized",
                "start_production",
                "list_recipes",
                "get_recipe"
            ]
        );
        assert_eq!(seen[2]["session"], "s-1", "the session is kept");
        assert_eq!(
            seen[3]["args"],
            json!({"section": "hooks", "handle": "h-1", "query": "pop"})
        );
    }

    #[test]
    fn without_a_sign_in_the_agent_is_told_to_work_without_the_catalog() {
        let refused = with_host(
            |_, _| Ok(json!({"status": 401, "headers": {}, "body": "{}"})),
            || Bikin::default().recipes("hooks", "", ""),
        );
        assert!(refused.unwrap_err().message.contains("not signed in"));
    }
}
