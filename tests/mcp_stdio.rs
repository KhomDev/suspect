use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const STATELESS: &str = "2026-07-28";

const LONGEST_WAIT: Duration = Duration::from_secs(45);

struct Client {
    server: Child,
    input: Option<ChildStdin>,
    answers: Receiver<String>,
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

impl Client {
    fn start(settings: &[(&str, &str)]) -> Client {
        Client::run(
            Command::new(env!("CARGO_BIN_EXE_suspect-mcp"))
                .env("SUSPECT_BIN", env!("CARGO_BIN_EXE_suspect")),
            settings,
        )
    }

    fn run(command: &mut Command, settings: &[(&str, &str)]) -> Client {
        for name in ["SUSPECT_MCP_ROOT", "SUSPECT_MCP_TIMEOUT_SECS"] {
            command.env_remove(name);
        }
        let mut server = command
            .envs(settings.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(server.stdout.take().unwrap());
        let (sender, answers) = channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Client {
            input: server.stdin.take(),
            answers,
            server,
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        self.send_unfinished(bytes);
        self.send_unfinished(b"\n");
    }

    fn send_unfinished(&mut self, bytes: &[u8]) {
        let input = self.input.as_mut().unwrap();
        input.write_all(bytes).unwrap();
        input.flush().unwrap();
    }

    fn receive(&mut self) -> Value {
        let line = self
            .answers
            .recv_timeout(LONGEST_WAIT)
            .expect("the server answers");
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"))
    }

    fn ask(&mut self, message: &Value) -> Value {
        self.send(message.to_string().as_bytes());
        self.receive()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.ask(&json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }))
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let answer = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        assert_eq!(answer["id"], 7);
        answer["result"].clone()
    }

    fn text_of(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.call(tool, arguments);
        assert_eq!(result["isError"], false, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    fn refusal_of(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.call(tool, arguments);
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    fn finish(mut self) {
        self.input = None;
        let start = Instant::now();
        loop {
            if let Some(status) = self.server.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            assert!(start.elapsed() < LONGEST_WAIT, "the server stops");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn example(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
        .display()
        .to_string()
}

fn command_line(arguments: &[&str]) -> String {
    let run = Command::new(env!("CARGO_BIN_EXE_suspect"))
        .args(arguments)
        .output()
        .unwrap();
    assert!(run.status.success());
    String::from_utf8(run.stdout).unwrap()
}

fn git(repository: &Path, arguments: &[&str]) {
    let run = Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

fn program(check: &str) -> String {
    format!(
        "use anchor_lang::prelude::*;
#[program]
pub mod shop {{
    use super::*;
    pub fn close(ctx: Context<Close>) -> Result<()> {{
        ctx.accounts.shop.open = false;
        Ok(())
    }}
}}
#[derive(Accounts)]
pub struct Close<'info> {{
    #[account(mut{check})]
    pub shop: Account<'info, Shop>,
    pub owner: Signer<'info>,
}}
#[account]
pub struct Shop {{
    pub owner: Pubkey,
    pub open: bool,
}}
"
    )
}

fn repository_that_drops_has_one(at: &Path) {
    std::fs::create_dir_all(at.join("src")).unwrap();
    git(at, &["init", "-q", "-b", "main"]);
    for check in [", has_one = owner", ""] {
        std::fs::write(at.join("src/lib.rs"), program(check)).unwrap();
        git(at, &["add", "."]);
        git(at, &["commit", "-q", "-m", "version"]);
    }
}

fn large_program(instructions: usize, checks_in_each: usize) -> String {
    let mut handlers = String::new();
    let mut accounts = String::new();
    for n in 0..instructions {
        handlers.push_str(&format!(
            "    pub fn step_{n}(ctx: Context<Step{n}>, amount: u64) -> Result<()> {{\n"
        ));
        for line in 0..checks_in_each {
            handlers.push_str(&format!(
                "        require!(amount != {line} || ctx.accounts.shop.total > {line}, Failure::Bad);\n"
            ));
        }
        handlers.push_str("        ctx.accounts.shop.total = amount;\n        Ok(())\n    }\n");
        accounts.push_str(&format!(
            "#[derive(Accounts)]\npub struct Step{n}<'info> {{\n    #[account(mut)]\n    pub shop: Account<'info, Shop>,\n    pub owner: Signer<'info>,\n}}\n"
        ));
    }
    format!(
        "use anchor_lang::prelude::*;\n#[program]\npub mod shop {{\n    use super::*;\n{handlers}}}\n{accounts}#[account]\npub struct Shop {{\n    pub total: u64,\n}}\n"
    )
}

#[test]
fn a_handshake_gets_the_version_it_asked_for_or_the_newest_one() {
    let mut client = Client::start(&[]);
    for version in ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"] {
        let answer = client.request("initialize", json!({ "protocolVersion": version }));
        assert_eq!(answer["result"]["protocolVersion"], version);
        assert_eq!(answer["result"]["serverInfo"]["name"], "suspect");
        assert!(answer["result"]["capabilities"]["tools"].is_object());
    }
    for params in [json!({ "protocolVersion": "1999-01-01" }), json!({})] {
        let answer = client.request("initialize", params);
        assert_eq!(answer["result"]["protocolVersion"], "2025-11-25");
    }
    client.send(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(client.request("ping", json!({}))["result"], json!({}));
    client.finish();
}

#[test]
fn the_program_and_arguments_in_the_registry_entry_start_the_server() {
    let entry: Value = serde_json::from_str(include_str!("../server.json")).unwrap();
    let package = &entry["packages"][0];
    assert_eq!(package["registryType"], "cargo");
    assert_eq!(package["identifier"], "suspect");
    let arguments: Vec<&str> = package["packageArguments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| argument["value"].as_str().unwrap())
        .collect();
    let program_named_like_the_package = env!("CARGO_BIN_EXE_suspect");
    let mut client = Client::run(
        Command::new(program_named_like_the_package)
            .args(arguments)
            .env_remove("SUSPECT_BIN"),
        &[],
    );
    let answer = client.request("initialize", json!({ "protocolVersion": "2025-11-25" }));
    assert_eq!(answer["result"]["serverInfo"]["name"], "suspect");
    let map = client.text_of("suspect_map", json!({ "target": example("two-withdraws") }));
    assert!(map.contains("suspect map"), "{map}");
    client.finish();
}

#[test]
fn a_client_without_a_handshake_is_answered_per_request() {
    let mut client = Client::start(&[]);
    let meta = |version: &str| {
        json!({ "_meta": {
            "io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientCapabilities": {}
        }})
    };
    let found = client.request("server/discover", meta(STATELESS));
    assert_eq!(found["result"]["supportedVersions"], json!([STATELESS]));
    assert_eq!(found["result"]["resultType"], "complete");

    let list = client.request("tools/list", meta(STATELESS));
    assert_eq!(list["result"]["resultType"], "complete");
    assert!(list["result"]["ttlMs"].is_u64());
    assert_eq!(list["result"]["cacheScope"], "public");

    let mut params = meta(STATELESS);
    params["name"] = json!("suspect_map");
    params["arguments"] = json!({ "target": example("two-withdraws") });
    let called = client.request("tools/call", params);
    assert_eq!(called["result"]["resultType"], "complete");
    assert_eq!(called["result"]["isError"], false);

    let refused = client.request("tools/list", meta("2031-01-01"));
    assert_eq!(refused["error"]["code"], -32022);
    assert_eq!(
        refused["error"]["data"],
        json!({ "supported": [STATELESS], "requested": "2031-01-01" })
    );
    let bare = client.request("server/discover", json!({}));
    assert_eq!(bare["error"]["code"], -32602);
    let without_capabilities = client.request(
        "tools/list",
        json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": STATELESS } }),
    );
    assert_eq!(without_capabilities["error"]["code"], -32602);
    client.finish();
}

#[test]
fn malformed_messages_are_answered_and_the_server_keeps_serving() {
    let mut client = Client::start(&[]);
    client.send(b"{not json");
    assert_eq!(client.receive()["error"]["code"], -32700);
    client.send(b"\xff\xfe");
    assert_eq!(client.receive()["error"]["code"], -32700);
    client.send(&vec![b'a'; 5 * 1024 * 1024]);
    assert_eq!(client.receive()["error"]["code"], -32700);
    client.send(b"");
    client
        .send(br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#);
    for (message, code) in [
        (json!(3), -32600),
        (json!([]), -32600),
        (json!({ "jsonrpc": "2.0", "id": 1 }), -32600),
        (
            json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
            -32600,
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 1, "method": "nothing/here" }),
            -32601,
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call" }),
            -32602,
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "suspect_map", "arguments": [] } }),
            -32602,
        ),
    ] {
        assert_eq!(client.ask(&message)["error"]["code"], code, "{message}");
    }
    let batch = client.ask(&json!([
        { "jsonrpc": "2.0", "id": "a", "method": "ping" },
        { "jsonrpc": "2.0", "method": "notifications/initialized" }
    ]));
    assert_eq!(
        batch,
        json!([{ "jsonrpc": "2.0", "id": "a", "result": {} }])
    );
    client.finish();
}

const LARGEST_MESSAGE: usize = 4 * 1024 * 1024;

fn ping_of(bytes: usize) -> Vec<u8> {
    let (start, end) = (
        r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":{"padding":""#,
        r#""}}"#,
    );
    let padding = "a".repeat(bytes - start.len() - end.len());
    format!("{start}{padding}{end}").into_bytes()
}

#[test]
fn a_message_may_be_as_large_as_the_limit_and_the_last_one_needs_no_line_break() {
    for (bytes, answered) in [
        (100, true),
        (LARGEST_MESSAGE, true),
        (LARGEST_MESSAGE + 1, false),
    ] {
        let mut client = Client::start(&[]);
        client.send_unfinished(&ping_of(bytes));
        client.input = None;
        let answer = client.receive();
        assert_eq!(
            answer.get("result").is_some(),
            answered,
            "{bytes}: {answer}"
        );
        client.finish();
    }
    let mut client = Client::start(&[]);
    client.send(&ping_of(LARGEST_MESSAGE));
    assert_eq!(client.receive()["result"], json!({}));
    client.send(&ping_of(LARGEST_MESSAGE + 1));
    assert_eq!(client.receive()["error"]["code"], -32700);
    assert_eq!(client.request("ping", json!({}))["result"], json!({}));
    client.finish();
}

#[test]
fn a_request_id_is_a_string_or_any_integer() {
    let mut client = Client::start(&[]);
    for id in [json!("a"), json!(0), json!(-5), json!(u64::MAX)] {
        let answer = client.ask(&json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }));
        assert_eq!(answer, json!({ "jsonrpc": "2.0", "id": id, "result": {} }));
    }
    for id in [json!(1.5), json!(true), json!([1])] {
        let answer = client.ask(&json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }));
        assert_eq!(answer["error"]["code"], -32600, "{answer}");
    }
    client.finish();
}

#[test]
fn only_reading_tools_are_offered() {
    let mut client = Client::start(&[]);
    let list = client.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["suspect_map", "suspect_diff", "suspect_coverage"]);
    for tool in tools {
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["openWorldHint"], false);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }
    for removed in ["suspect_scan", "suspect_confirm"] {
        let answer = client.request("tools/call", json!({ "name": removed, "arguments": {} }));
        assert_eq!(answer["error"]["code"], -32602, "{answer}");
    }
    client.finish();
}

#[test]
fn a_map_is_a_summary_until_more_is_asked_for() {
    let mut client = Client::start(&[]);
    let target = example("two-withdraws");
    let summary = client.text_of("suspect_map", json!({ "target": target }));
    assert_eq!(summary, command_line(&["map", &target]));
    let one = client.text_of(
        "suspect_map",
        json!({ "target": target, "instruction": "withdraw_fees" }),
    );
    assert_eq!(
        one,
        command_line(&["map", "--instruction", "withdraw_fees", &target])
    );
    assert!(one.contains("instruction withdraw_fees ["), "{one}");
    assert!(!one.contains("instruction withdraw ["), "{one}");
    assert!(
        one.contains("disagreements that name this instruction"),
        "{one}"
    );
    let whole = client.text_of("suspect_map", json!({ "target": target, "format": "json" }));
    let whole: Value = serde_json::from_str(&whole).unwrap();
    assert_eq!(whole["schema"], "suspect.map/v2");
    let missing = client.refusal_of(
        "suspect_map",
        json!({ "target": target, "instruction": "nope" }),
    );
    assert!(missing.contains("withdraw, withdraw_fees"), "{missing}");
    client.finish();
}

#[test]
fn coverage_names_what_was_not_followed() {
    let place = tempfile::tempdir().unwrap();
    let source = program("").replace(
        "ctx.accounts.shop.open = false;",
        "outside::guard(&ctx.accounts.shop)?;",
    );
    std::fs::write(place.path().join("lib.rs"), source).unwrap();
    let mut client = Client::start(&[]);
    let text = client.text_of("suspect_coverage", json!({ "target": place.path() }));
    assert!(text.contains("bodies read: 1 of 1"), "{text}");
    assert!(text.contains("close [") && text.contains("guard"), "{text}");
    client.finish();
}

#[test]
fn a_diff_reads_two_paths_or_two_revisions() {
    let place = tempfile::tempdir().unwrap();
    let (old, new) = (place.path().join("old.rs"), place.path().join("new.rs"));
    std::fs::write(&old, program(", has_one = owner")).unwrap();
    std::fs::write(&new, program("")).unwrap();
    let repository = place.path().join("repository");
    repository_that_drops_has_one(&repository);

    let mut client = Client::start(&[]);
    let paths = client.text_of("suspect_diff", json!({ "old": old, "new": new }));
    let revisions = client.text_of(
        "suspect_diff",
        json!({ "repository": repository, "revisions": "HEAD~1..HEAD" }),
    );
    for text in [&paths, &revisions] {
        assert!(text.contains("close"), "{text}");
        assert!(text.contains("removed"), "{text}");
    }
    let as_json = client.text_of(
        "suspect_diff",
        json!({ "old": old, "new": new, "format": "json" }),
    );
    let as_json: Value = serde_json::from_str(&as_json).unwrap();
    assert_eq!(as_json["schema"], "suspect.diff/v1", "{as_json}");
    assert!(paths.starts_with("suspect diff"), "{paths}");
    let same = client.text_of("suspect_diff", json!({ "old": new, "new": new }));
    assert!(!same.contains("removed:"), "{same}");
    for incomplete in [
        json!({}),
        json!({ "old": old }),
        json!({ "repository": repository }),
        json!({ "old": old, "new": new, "revisions": "a..b" }),
    ] {
        let why = client.refusal_of("suspect_diff", incomplete);
        assert!(why.starts_with("give `old` and `new`"), "{why}");
    }
    client.finish();
}

#[test]
fn a_wrong_argument_is_refused_by_name() {
    let mut client = Client::start(&[]);
    let target = example("two-withdraws");
    for (arguments, part) in [
        (json!({}), "missing argument `target`"),
        (json!({ "target": 4 }), "`target` must be a string"),
        (json!({ "target": "" }), "`target` must hold"),
        (json!({ "target": "a".repeat(4097) }), "`target` must hold"),
        (
            json!({ "target": "a".repeat(4096) }),
            "`target`: cannot open",
        ),
        (json!({ "target": "--sarif" }), "`target` must not start"),
        (json!({ "target": "a\nb" }), "`target` must not start"),
        (
            json!({ "target": "no/such/place" }),
            "`target`: cannot open",
        ),
        (
            json!({ "target": target, "emit": "x" }),
            "unknown argument `emit`",
        ),
        (
            json!({ "target": target, "framework": "cobol" }),
            "`framework` must be one of",
        ),
        (
            json!({ "target": target, "instruction": "withdraw", "format": "json" }),
            "give `instruction` or `format`",
        ),
    ] {
        let why = client.refusal_of("suspect_map", arguments);
        assert!(why.starts_with(part), "{part}: {why}");
    }
    client.finish();
}

#[test]
fn a_root_admits_what_is_inside_and_refuses_the_rest() {
    let place = tempfile::tempdir().unwrap();
    let root = place.path().join("root");
    let outside = place.path().join("outside");
    for dir in [&root, &outside] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("lib.rs"), program("")).unwrap();
    }
    let mut client = Client::start(&[("SUSPECT_MCP_ROOT", root.to_str().unwrap())]);
    for inside in [root.clone(), PathBuf::from("lib.rs"), PathBuf::from(".")] {
        let text = client.text_of("suspect_map", json!({ "target": inside }));
        assert!(text.contains("close"), "{text}");
    }
    for refused in [
        outside.clone(),
        PathBuf::from("../outside/lib.rs"),
        root.join("..").join("outside"),
    ] {
        for (tool, arguments) in [
            ("suspect_map", json!({ "target": refused })),
            ("suspect_coverage", json!({ "target": refused })),
            ("suspect_diff", json!({ "old": root, "new": refused })),
        ] {
            let why = client.refusal_of(tool, arguments);
            assert!(why.contains("is outside SUSPECT_MCP_ROOT"), "{why}");
        }
    }
    client.finish();
}

#[test]
fn a_root_also_holds_for_the_git_data_of_a_repository() {
    let place = tempfile::tempdir().unwrap();
    let parent = place.path().join("parent");
    repository_that_drops_has_one(&parent);
    let root = parent.join("root");
    let (own, linked) = (root.join("own"), root.join("linked"));
    repository_that_drops_has_one(&own);
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(
        linked.join(".git"),
        format!("gitdir: {}\n", parent.join(".git").display()),
    )
    .unwrap();

    let mut client = Client::start(&[("SUSPECT_MCP_ROOT", root.to_str().unwrap())]);
    let ask = |repository: &Path| json!({ "repository": repository, "revisions": "HEAD~1..HEAD" });
    let text = client.text_of("suspect_diff", ask(&own));
    assert!(text.contains("removed"), "{text}");
    let above = client.refusal_of("suspect_diff", ask(&root));
    assert!(above.contains("is not a git repository"), "{above}");
    let pointer = client.refusal_of("suspect_diff", ask(&linked));
    assert!(
        pointer.contains("git data is outside SUSPECT_MCP_ROOT"),
        "{pointer}"
    );
    client.finish();
}

#[cfg(unix)]
fn link_folder(from: &Path, to: &Path) {
    std::os::unix::fs::symlink(to, from).unwrap();
}

#[cfg(windows)]
fn link_folder(from: &Path, to: &Path) {
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([from, to].map(|path| path.display().to_string().replace('/', "\\")))
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(made.success());
}

#[cfg(unix)]
fn link_file(from: &Path, to: &Path) {
    std::os::unix::fs::symlink(to, from).unwrap();
}

#[cfg(windows)]
fn link_file(from: &Path, to: &Path) {
    std::os::windows::fs::symlink_file(to, from).unwrap();
}

struct Shared {
    place: tempfile::TempDir,
    added: String,
}

impl Shared {
    fn new() -> Shared {
        let place = tempfile::tempdir().unwrap();
        let root = place.path().join("root");
        let own = root.join("own");
        repository_that_drops_has_one(&own);
        let clone_to = |to: &Path| {
            git(
                place.path(),
                &[
                    "clone",
                    "-q",
                    "--no-hardlinks",
                    own.to_str().unwrap(),
                    to.to_str().unwrap(),
                ],
            );
        };
        let outside = place.path().join("outside");
        clone_to(&outside);
        let only_outside = program("").replace("pub fn close", "pub fn only_outside");
        std::fs::write(outside.join("src/lib.rs"), only_outside).unwrap();
        git(&outside, &["commit", "-q", "-a", "-m", "version"]);
        let head = Command::new("git")
            .arg("-C")
            .arg(&outside)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        clone_to(&root.join("middle"));
        Shared {
            added: String::from_utf8(head.stdout).unwrap().trim().to_string(),
            place,
        }
    }

    fn root(&self) -> PathBuf {
        self.place.path().join("root")
    }

    fn objects(&self, repository: &str) -> PathBuf {
        self.place.path().join(repository).join(".git/objects")
    }

    fn share(&self, repository: &str, line: &str) {
        let file = self.objects(repository).join("info/alternates");
        std::fs::write(file, format!("# shared\n\n{line}\n")).unwrap();
    }

    fn ask(&self, settings: &[(&str, &str)], revisions: &str) -> Result<String, String> {
        let root = self.root();
        let mut settings = settings.to_vec();
        settings.push(("SUSPECT_MCP_ROOT", root.to_str().unwrap()));
        let mut client = Client::start(&settings);
        let result = client.call(
            "suspect_diff",
            json!({ "repository": "own", "revisions": revisions }),
        );
        client.finish();
        let text = result["content"][0]["text"].as_str().unwrap().to_string();
        if result["isError"] == true {
            Err(text)
        } else {
            Ok(text)
        }
    }

    fn assert_refused(&self, case: &str) {
        for revisions in [format!("HEAD..{}", self.added), "HEAD~1..HEAD".to_string()] {
            let why = self.ask(&[], &revisions).expect_err(case);
            assert!(
                why.contains("git data is outside SUSPECT_MCP_ROOT"),
                "{case}: {why}"
            );
        }
    }
}

#[test]
fn an_object_store_outside_the_root_is_refused_however_it_is_named() {
    let absolute = |shared: &Shared| shared.objects("outside").display().to_string();
    for case in ["absolute", "relative", "quoted"] {
        let shared = Shared::new();
        let line = match case {
            "absolute" => absolute(&shared),
            "relative" => "../../../../outside/.git/objects".to_string(),
            _ => format!("\"{}\"", absolute(&shared).replace('\\', "/")),
        };
        shared.share("root/own", &line);
        shared.assert_refused(case);
    }

    let shared = Shared::new();
    shared.share("root/own", "../../../middle/.git/objects");
    shared.share("root/middle", &absolute(&shared));
    shared.assert_refused("an alternate of an alternate");
}

#[test]
fn a_link_from_the_git_data_to_the_outside_is_refused() {
    let shared = Shared::new();
    let (own, outside) = (shared.objects("root/own"), shared.objects("outside"));
    std::fs::rename(&own, own.with_file_name("kept")).unwrap();
    link_folder(&own, &outside);
    shared.assert_refused("objects");

    let shared = Shared::new();
    let (own, outside) = (shared.objects("root/own"), shared.objects("outside"));
    git(
        &shared.place.path().join("outside"),
        &["repack", "-a", "-d", "-q"],
    );
    std::fs::remove_dir_all(own.join("pack")).unwrap();
    link_folder(&own.join("pack"), &outside.join("pack"));
    shared.assert_refused("objects/pack");

    let shared = Shared::new();
    let (own, outside) = (shared.objects("root/own"), shared.objects("outside"));
    let (folder, file) = shared.added.split_at(2);
    std::fs::create_dir_all(own.join(folder)).unwrap();
    link_file(
        &own.join(folder).join(file),
        &outside.join(folder).join(file),
    );
    shared.assert_refused("one object");

    let shared = Shared::new();
    let (own, outside) = (shared.objects("root/own"), shared.objects("outside"));
    shared.share("outside", outside.to_str().unwrap());
    link_file(
        &own.join("info/alternates"),
        &outside.join("info/alternates"),
    );
    shared.assert_refused("info/alternates");
}

#[test]
fn a_line_of_a_file_outside_the_root_is_not_repeated_in_an_error_of_git() {
    let shared = Shared::new();
    let secret = shared.place.path().join("secret.txt");
    std::fs::write(&secret, "a secret line\n").unwrap();
    link_file(&shared.root().join("own/.git/packed-refs"), &secret);
    let why = shared.ask(&[], "HEAD~1..no-such-branch").unwrap_err();
    assert!(!why.contains("a secret line"), "{why}");
    shared.assert_refused("packed-refs");
}

#[test]
fn the_environment_of_the_server_does_not_add_an_object_store() {
    let shared = Shared::new();
    let outside = shared.objects("outside").display().to_string();
    let git_dir = outside.replace("objects", "");
    for (name, value) in [
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", &outside),
        ("GIT_OBJECT_DIRECTORY", &outside),
        ("GIT_COMMON_DIR", &git_dir),
        ("GIT_DIR", &git_dir),
    ] {
        let setting = [(name, value.as_str())];
        let why = shared
            .ask(&setting, &format!("HEAD..{}", shared.added))
            .expect_err(name);
        assert!(why.contains("no commit named"), "{name}: {why}");
        let text = shared.ask(&setting, "HEAD~1..HEAD").expect(name);
        assert!(text.contains("checks removed"), "{name}: {text}");
    }
}

#[test]
fn an_object_store_inside_the_root_still_works() {
    let shared = Shared::new();
    let inside = shared.root().join("store");
    std::fs::rename(shared.place.path().join("outside"), &inside).unwrap();
    let store = inside.join(".git/objects");
    let revisions = format!("HEAD..{}", shared.added);
    assert!(shared.ask(&[], &revisions).is_err());
    let works = |case: &str| {
        let text = shared.ask(&[], &revisions).expect(case);
        assert!(text.contains("only_outside"), "{case}: {text}");
    };

    shared.share("root/own", store.to_str().unwrap());
    works("absolute");
    shared.share("root/own", "../../../middle/.git/objects");
    shared.share("root/middle", "../../../store/.git/objects");
    shared.share("root/store", "../../../own/.git/objects");
    works("a circle of relative alternates");

    git(
        &shared.root().join("own"),
        &["update-ref", "refs/info/alternates", "HEAD"],
    );
    works("a name in refs that looks like a list of alternates");

    std::fs::remove_file(shared.objects("root/own").join("info/alternates")).unwrap();
    let (folder, file) = shared.added.split_at(2);
    let own = shared.objects("root/own").join(folder);
    std::fs::create_dir_all(&own).unwrap();
    link_file(&own.join(file), &store.join(folder).join(file));
    assert!(!shared.ask(&[], "HEAD~1..HEAD").unwrap().is_empty());

    let elsewhere = shared.place.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let hooks = shared.root().join("own/.git/hooks");
    std::fs::remove_dir_all(&hooks).unwrap();
    link_folder(&hooks, &elsewhere);
    assert!(!shared.ask(&[], "HEAD~1..HEAD").unwrap().is_empty());
}

#[test]
fn a_linked_settings_file_outside_the_root_is_refused() {
    let shared = Shared::new();
    let outside = shared.place.path().join("outside");
    let root = shared.root();
    for file in ["remappings.txt", "foundry.toml"] {
        std::fs::write(outside.join(file), "a/=b/\n").unwrap();
        let link = root.join("own").join(file);
        link_file(&link, &outside.join(file));
        let mut client = Client::start(&[("SUSPECT_MCP_ROOT", root.to_str().unwrap())]);
        let why = client.refusal_of("suspect_map", json!({ "target": "own" }));
        assert!(why.contains("is outside SUSPECT_MCP_ROOT"), "{file}: {why}");
        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, "a/=b/\n").unwrap();
        client.text_of("suspect_map", json!({ "target": "own" }));
        client.finish();
    }
}

#[test]
fn a_very_large_program_gets_a_short_answer_or_a_time_limit() {
    let place = tempfile::tempdir().unwrap();
    let source = place.path().join("lib.rs");
    std::fs::write(&source, large_program(600, 1)).unwrap();
    let ask = json!({ "target": place.path() });

    let mut patient = Client::start(&[("SUSPECT_MCP_TIMEOUT_SECS", "600")]);
    let summary = patient.text_of("suspect_map", ask.clone());
    assert!(summary.contains("600 instructions"), "{summary}");
    assert!(summary.len() < 20_000, "{} bytes", summary.len());
    let whole = patient.refusal_of(
        "suspect_map",
        json!({ "target": place.path(), "format": "json" }),
    );
    assert!(whole.contains("one `instruction`"), "{whole}");
    patient.finish();

    std::fs::write(&source, large_program(600, 30)).unwrap();
    let mut hasty = Client::start(&[("SUSPECT_MCP_TIMEOUT_SECS", "1")]);
    let why = hasty.refusal_of("suspect_map", ask);
    assert!(why.contains("SUSPECT_MCP_TIMEOUT_SECS"), "{why}");
    assert_eq!(hasty.request("ping", json!({}))["result"], json!({}));
    hasty.finish();
}

#[test]
fn a_wrong_setting_stops_the_server_and_names_it() {
    for (name, value) in [
        ("SUSPECT_MCP_ROOT", "no/such/place"),
        ("SUSPECT_MCP_TIMEOUT_SECS", "0"),
        ("SUSPECT_MCP_TIMEOUT_SECS", "soon"),
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_suspect-mcp"))
            .env(name, value)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(2), "{name}={value}");
        let why = String::from_utf8_lossy(&run.stderr).into_owned();
        assert!(why.contains(name), "{why}");
        assert!(run.stdout.is_empty());
    }
}
