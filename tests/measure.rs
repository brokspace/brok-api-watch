//! Measures how often a warning is wrong, on a small example (`tests/fixture`):
//! a provider `api` with an OpenAPI file, a protobuf file, a GraphQL schema and
//! a routes file, and a consumer `web` with real uses and look-alikes.
//!
//! Each scenario edits a file of the provider the way a developer would and
//! lists the lines of `web` that really depend on what changed. A cited line
//! that is not listed is a false positive; a listed line that is not cited is a
//! miss. The numbers are printed (`cargo test -- --nocapture`) and the test
//! fails if they get worse than the thresholds below.

use std::path::{Path, PathBuf};

use brok_api_watch::watch::{self, Watch};

/// Most false positives among the cited lines, and fewest real uses found.
const MAX_FALSE_POSITIVE_RATE: f64 = 0.25;
const MIN_RECALL: f64 = 0.85;

struct Scenario {
    name: &'static str,
    file: &'static str,
    from: &'static str,
    to: &'static str,
    /// (file of web, text of the line) of the real uses.
    uses: &'static [(&'static str, &'static str)],
}

const OPENAPI: &str = "openapi.yaml";
const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "remove GET /users/{id}",
        file: OPENAPI,
        from: "  /users/{id}:\n    get:\n      operationId: getUserById\n      summary: Reads a user\n      responses:\n        \"200\":\n          content:\n            application/json:\n              schema: {$ref: \"#/components/schemas/User\"}\n",
        to: "",
        uses: &[
            ("src/api/users.ts", "fetch(`/users/${id}`)"),
            ("src/api/users.ts", "export async function getUserById"),
            ("src/__mocks__/users.ts", "fetch('/users/1')"),
        ],
    },
    Scenario {
        name: "change the User schema, used by GET /users/{id}",
        file: OPENAPI,
        from: "        email: {type: string}\n    NewUser:",
        to: "        email: {type: integer}\n    NewUser:",
        uses: &[
            ("src/api/users.ts", "fetch(`/users/${id}`)"),
            ("src/api/users.ts", "export async function getUserById"),
            ("src/__mocks__/users.ts", "fetch('/users/1')"),
        ],
    },
    Scenario {
        name: "change the body of POST /users",
        file: OPENAPI,
        from: "    NewUser:\n      type: object\n",
        to: "    NewUser:\n      type: object\n      required: [email]\n",
        uses: &[
            ("src/api/users.ts", "fetch('/users', { method: 'POST'"),
            ("src/api/users.ts", "export function createUser"),
        ],
    },
    Scenario {
        name: "remove GET /orders",
        file: OPENAPI,
        from: "  /orders:\n    get:\n      responses: {\"200\": {description: the orders}}\n",
        to: "",
        uses: &[("src/api/orders.ts", "fetch('/orders')")],
    },
    Scenario {
        name: "remove DELETE /orders/{id}",
        file: OPENAPI,
        from: "  /orders/{id}:\n    delete:\n      responses: {\"204\": {description: gone}}\n",
        to: "",
        uses: &[("src/api/orders.ts", "method: 'DELETE'")],
    },
    Scenario {
        name: "remove GET /health",
        file: OPENAPI,
        from: "  /health:\n    get:\n      responses: {\"200\": {description: ok}}\n",
        to: "",
        uses: &[("src/api/health.ts", "fetch('/health')")],
    },
    Scenario {
        name: "remove rpc GetUser",
        file: "proto/user.proto",
        from: "  rpc GetUser(GetUserRequest) returns (User);\n",
        to: "",
        uses: &[("src/api/users.ts", "userService.getUser({ id })")],
    },
    Scenario {
        name: "change rpc ListUsers",
        file: "proto/user.proto",
        from: "returns (stream User);",
        to: "returns (ListUsersResponse);",
        uses: &[("src/api/users.ts", "userService.listUsers({ page })")],
    },
    Scenario {
        name: "remove Query.invoices",
        file: "schema.graphql",
        from: "  invoices(first: Int): [Invoice!]!\n",
        to: "",
        uses: &[("src/api/billing.ts", "invoices(first: 10)")],
    },
    Scenario {
        name: "change User.lastLogin",
        file: "schema.graphql",
        from: "  lastLogin: String\n",
        to: "  lastLogin: Int\n",
        uses: &[("src/api/billing.ts", "user(id: \"me\") { lastLogin }")],
    },
    Scenario {
        name: "remove the route /admin/stats",
        file: "src/routes/admin.ts",
        from: "app.get('/admin/stats', stats)\n",
        to: "",
        uses: &[("src/api/orders.ts", "fetch('/admin/stats')")],
    },
];

/// Edits that change nothing a consumer depends on.
const HARMLESS: &[(&str, &str, &str)] = &[
    (OPENAPI, "summary: Reads a user", "summary: Returns the user with this id"),
    (OPENAPI, "description: A user", "description: Someone with an account"),
    ("proto/user.proto", "syntax = \"proto3\";", "syntax = \"proto3\";\n// Users of the shop."),
    ("src/routes/admin.ts", "stats)", "statistics)"),
];

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Example {
    _dir: tempfile::TempDir,
    api: PathBuf,
    web: PathBuf,
}

fn example() -> Example {
    let dir = tempfile::tempdir().unwrap();
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture"), dir.path());
    Example { api: dir.path().join("api"), web: dir.path().join("web"), _dir: dir }
}

fn edit(root: &Path, file: &str, from: &str, to: &str) {
    let path = root.join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{file} does not contain {from:?}");
    std::fs::write(path, text.replacen(from, to, 1)).unwrap();
}

#[test]
fn the_false_positive_rate_on_the_example() {
    let (mut cited, mut false_positives, mut real, mut found) = (0, 0, 0, 0);
    for scenario in SCENARIOS {
        let ex = example();
        let mut watch = Watch::default();
        watch.prime("api", &ex.api);
        edit(&ex.api, scenario.file, scenario.from, scenario.to);
        let deltas = watch.changes("api", &ex.api, &[scenario.file.to_owned()], &[]);
        assert!(!deltas.is_empty(), "{}: the change was not noticed", scenario.name);
        let findings = watch::analyze(&deltas, &[("web".into(), ex.web.clone())], 50);

        let mut hits: Vec<(String, String)> = Vec::new();
        for finding in &findings {
            for c in &finding.citations {
                let hit = (c.path.clone(), c.text.clone());
                if !hits.contains(&hit) {
                    hits.push(hit);
                }
            }
        }
        let is_use = |hit: &(String, String)| scenario.uses.iter().any(|(f, t)| hit.0 == *f && hit.1.contains(t));
        let wrong: Vec<_> = hits.iter().filter(|h| !is_use(h)).collect();
        let hit_uses = scenario.uses.iter().filter(|(f, t)| hits.iter().any(|h| h.0 == *f && h.1.contains(t))).count();
        println!(
            "{:<48} cited {:>2}, false {:>2}, real uses found {}/{}   {:?}",
            scenario.name,
            hits.len(),
            wrong.len(),
            hit_uses,
            scenario.uses.len(),
            wrong
        );
        cited += hits.len();
        false_positives += wrong.len();
        real += scenario.uses.len();
        found += hit_uses;
    }
    let fp_rate = false_positives as f64 / cited as f64;
    let recall = found as f64 / real as f64;
    println!(
        "cited {cited}, false positives {false_positives} ({:.0}%), real uses found {found}/{real} ({:.0}%)",
        fp_rate * 100.0,
        recall * 100.0
    );
    assert!(fp_rate <= MAX_FALSE_POSITIVE_RATE, "false positive rate {fp_rate:.2}");
    assert!(recall >= MIN_RECALL, "recall {recall:.2}");
}

#[test]
fn edits_that_change_no_contract_raise_nothing_and_additions_neither() {
    for (file, from, to) in HARMLESS {
        let ex = example();
        let mut watch = Watch::default();
        watch.prime("api", &ex.api);
        edit(&ex.api, file, from, to);
        assert!(watch.changes("api", &ex.api, &[(*file).to_owned()], &[]).is_empty(), "{file}: {from} -> {to}");
    }
    let ex = example();
    let mut watch = Watch::default();
    watch.prime("api", &ex.api);
    edit(
        &ex.api,
        OPENAPI,
        "  /health:",
        "  /ready:\n    get:\n      responses: {\"200\": {description: ok}}\n  /health:",
    );
    assert!(watch.changes("api", &ex.api, &[OPENAPI.to_owned()], &[]).is_empty());
}

#[test]
fn a_half_typed_file_keeps_what_was_known_and_a_deleted_one_removes_everything() {
    let ex = example();
    let mut watch = Watch::default();
    watch.prime("api", &ex.api);
    std::fs::write(ex.api.join(OPENAPI), "openapi: 3.0.3\npaths: [").unwrap();
    assert!(watch.changes("api", &ex.api, &[OPENAPI.to_owned()], &[]).is_empty());
    std::fs::remove_file(ex.api.join(OPENAPI)).unwrap();
    let deltas = watch.changes("api", &ex.api, &[], &[OPENAPI.to_owned()]);
    assert_eq!(deltas.len(), 5, "{deltas:?}");
}

#[test]
fn relationships_are_read_from_brok_yml() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".brokspace")).unwrap();
    std::fs::write(
        dir.path().join(".brokspace/brok.yml"),
        "workspace:\n  members:\n    web: {path: ../web}\n    mobile: {path: ../mobile}\n    api: {path: ../api}\n    lib: {path: ../lib}\n  relationships:\n    - {from: web, kind: consumes_api, to: api}\n    - {from: mobile, kind: consumes_api, to: api}\n    - {from: web, kind: depends_on, to: lib}\n",
    )
    .unwrap();
    assert_eq!(watch::consumers_of(dir.path(), "api"), ["mobile", "web"]);
    assert!(watch::consumers_of(dir.path(), "lib").is_empty());
    assert_eq!(watch::providers(dir.path()), ["api"]);
    assert!(watch::consumers_of(&dir.path().join("none"), "api").is_empty());
}
