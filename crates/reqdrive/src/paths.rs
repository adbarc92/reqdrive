use crate::workorder::WorkOrder;

/// Forge CI config (it runs on push), hook managers, agent config that loads into the next
/// call, and submodules.
pub const DEFAULT_DENIED: [&str; 8] = [
    ".github",
    ".forgejo",
    ".gitea",
    ".gitlab-ci.yml",
    ".husky",
    ".claude",
    ".mcp.json",
    ".gitmodules",
];

/// Fold a path to the form the denied-path checks compare. `\` becomes `/`, case is folded
/// (not only ASCII), empty and `.` components are dropped, `..` removes the component before
/// it, and trailing `.` and ` ` are stripped from every other component (Windows ignores them).
/// Git reports paths without any of these, so a prefix such as `src//auth` would otherwise
/// match nothing. Case-insensitive file systems (Windows, macOS) resolve these variants to
/// the same file, so over-matching is the safe direction.
fn norm(s: &str) -> String {
    // Char by char, so the result does not depend on context (`str::to_lowercase` maps a final
    // sigma differently). Through upper case first, so `ſ` and `s` fold together.
    let folded: String = s
        .replace('\\', "/")
        .chars()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .collect();
    let mut out: Vec<&str> = Vec::new();
    for c in folded.split('/') {
        match c {
            "" | "." => {}
            ".." if out.last().is_some_and(|prev| *prev != "..") => {
                out.pop();
            }
            _ if c.bytes().all(|b| b == b'.') => out.push(c),
            _ => out.push(c.trim_end_matches(['.', ' '])),
        }
    }
    out.join("/")
}

/// Exact path normalization for allow-list checks (`red_violations`): converts `\` to `/`
/// and drops empty and `.` components, without folding case, stripping trailing dots/spaces,
/// resolving `..` or dropping a leading `/`. Over-matching is only safe on deny checks; on
/// allow checks it would fail open on case-sensitive filesystems.
fn norm_exact(s: &str) -> String {
    let s = s.replace('\\', "/");
    let joined = s
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect::<Vec<_>>()
        .join("/");
    if s.starts_with('/') {
        format!("/{joined}")
    } else {
        joined
    }
}

/// True if `path == prefix` or `path` starts with `prefix + "/"` after separator-only
/// normalization (`norm_exact`). Used on allow checks so case/dot variants do not fail open.
/// A path with a `..` component is under nothing: `tests/../src/x` is not a test. Git never
/// reports one, so this only fails closed.
fn under_exact(path: &str, prefix: &str) -> bool {
    let path = norm_exact(path);
    if path.split('/').any(|c| c == "..") {
        return false;
    }
    let prefix = norm_exact(prefix);
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() {
        return false;
    }
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn under_any_exact(path: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| under_exact(path, p))
}

/// True if `path == prefix` or `path` starts with `prefix + "/"`, after `norm` on both
/// (so `\` counts as `/`, case and trailing dots/spaces are ignored). A trailing `/` on
/// `prefix` is ignored. An empty prefix matches nothing.
pub fn under(path: &str, prefix: &str) -> bool {
    let path = norm(path);
    let prefix = norm(prefix);
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() {
        return false;
    }
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn under_any(path: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| under(path, p))
}

#[derive(Debug, Clone)]
pub struct PathRules {
    pub denied: Vec<String>,
    pub frozen: Vec<String>,
    pub tests: Vec<String>,
}

impl PathRules {
    pub fn from_order(wo: &WorkOrder) -> PathRules {
        let mut denied: Vec<String> = DEFAULT_DENIED.iter().map(|s| s.to_string()).collect();
        denied.extend(wo.denied_paths.iter().cloned());
        PathRules {
            denied,
            frozen: wo.frozen_paths.clone(),
            tests: wo.test_paths.clone(),
        }
    }

    /// Paths under a denied prefix.
    pub fn denied_hits(&self, paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter(|p| under_any(p, &self.denied))
            .cloned()
            .collect()
    }

    /// Paths under neither `tests` nor `frozen`. Empty when `tests` is empty; the caller warns.
    /// Uses exact-case/dot matching (`under_any_exact`) so allow checks fail closed on
    /// case-sensitive filesystems.
    pub fn red_violations(&self, paths: &[String]) -> Vec<String> {
        if self.tests.is_empty() {
            return Vec::new();
        }
        paths
            .iter()
            .filter(|p| !under_any_exact(p, &self.tests) && !under_any_exact(p, &self.frozen))
            .cloned()
            .collect()
    }

    /// Paths that are red files, or under `tests` or `frozen`.
    pub fn green_violations(&self, paths: &[String], red_files: &[String]) -> Vec<String> {
        let red: Vec<String> = red_files.iter().map(|f| norm(f)).collect();
        paths
            .iter()
            .filter(|p| {
                red.contains(&norm(p)) || under_any(p, &self.tests) || under_any(p, &self.frozen)
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workorder::WorkOrder;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn rules() -> PathRules {
        PathRules {
            denied: s(&[".github", ".mcp.json"]),
            frozen: s(&["fixtures"]),
            tests: s(&["tests"]),
        }
    }

    #[test]
    fn under_prefix_semantics() {
        assert!(under("src/auth", "src/auth"));
        assert!(under("src/auth/x", "src/auth/"));
        assert!(!under("src/authz", "src/auth"));
        assert!(under("a\\b", "a"));
        assert!(!under("a", ""));
    }

    #[test]
    fn under_ignores_case_trailing_dots_spaces_and_dot_slash() {
        assert!(under(".CLAUDE/settings.json", ".claude"));
        assert!(under(".GitHub/workflows/x.yml", ".github"));
        assert!(under(".claude./x", ".claude"));
        assert!(under(".claude /x", ".claude"));
        assert!(under(".claude.", ".claude"));
        assert!(under("./src/a", "src"));
        assert!(under("src/a", "./src"));
        assert!(under("SRC\\A", "src/a/"));
        assert!(!under("src/authz", "SRC/auth"));
        assert!(!under("src/../x", "src/x"));
        assert!(!under("src/.x", "src/y"));
    }

    #[test]
    fn denied_hits_catch_case_variants() {
        let r = rules();
        assert_eq!(
            r.denied_hits(&s(&[".MCP.JSON", "src/x"])),
            s(&[".MCP.JSON"])
        );
        assert_eq!(r.denied_hits(&s(&[".GITHUB./a"])), s(&[".GITHUB./a"]));
    }

    #[test]
    fn denied_defaults_hit_workflows() {
        let wo: WorkOrder = serde_json::from_value(serde_json::json!({
            "schema": "story-work-order/0", "attempt_id": "a1",
            "story": {"id":"S","title":"t","description":"d","acceptance_criteria":[]},
            "workspace": "/w", "state_dir": "/s", "repo": {"remote": "origin"},
            "base_commit": "abc", "attempt_branch": "b", "tests_ref": "r",
            "inference": {"allow": []},
            "limits": {"turns": 1, "wall_clock_secs": 1, "tokens": 1}
        }))
        .unwrap();
        let r = PathRules::from_order(&wo);
        let hits = r.denied_hits(&s(&[
            ".github/workflows/ci.yml",
            ".mcp.json",
            "src/x.rs",
            ".forgejo/workflows/x.yml",
            ".gitea/workflows/x.yml",
            ".gitlab-ci.yml",
            "ci/.gitlab-ci.yml",
        ]));
        assert_eq!(
            hits,
            s(&[
                ".github/workflows/ci.yml",
                ".mcp.json",
                ".forgejo/workflows/x.yml",
                ".gitea/workflows/x.yml",
                ".gitlab-ci.yml",
            ])
        );
        assert_eq!(r.denied.len(), DEFAULT_DENIED.len());
    }

    #[test]
    fn red_violations_outside_tests_and_frozen() {
        let r = rules();
        let v = r.red_violations(&s(&["tests/a.rs", "fixtures/f", "src/x.rs"]));
        assert_eq!(v, s(&["src/x.rs"]));
    }

    #[test]
    fn red_violations_fail_closed_on_case_and_trailing_dot_variants() {
        let r = rules();
        let v = r.red_violations(&s(&[
            "tests/a.rs",
            "TESTS/a.rs",
            "tests./a.rs",
            "tests /a.rs",
            "FIXTURES/f",
        ]));
        assert_eq!(
            v,
            s(&["TESTS/a.rs", "tests./a.rs", "tests /a.rs", "FIXTURES/f"])
        );
    }

    #[test]
    fn red_violations_empty_when_no_test_paths() {
        let mut r = rules();
        r.tests.clear();
        assert!(r.red_violations(&s(&["src/x.rs"])).is_empty());
    }

    #[test]
    fn green_violations_cover_red_files_tests_and_frozen() {
        let r = rules();
        let v = r.green_violations(
            &s(&[
                "src/x.rs",
                "red/one.rs",
                "tests/a.rs",
                "fixtures/f",
                "src/ok.rs",
            ]),
            &s(&["red/one.rs"]),
        );
        assert_eq!(v, s(&["red/one.rs", "tests/a.rs", "fixtures/f"]));
    }

    #[test]
    fn under_collapses_empty_dot_and_parent_components() {
        for prefix in [
            "src//auth",
            "src/./auth",
            "src/auth//",
            "/src/auth",
            ".//src/auth",
            "src/x/../auth",
            "src\\\\auth",
        ] {
            assert!(under("src/auth/key.rs", prefix), "{prefix}");
            assert!(!under("src/authz/key.rs", prefix), "{prefix}");
        }
        assert!(under("docs/../.github/x.yml", ".github"));
        // `..` cannot climb past the start, and is never matched away.
        assert!(!under("../src/a", "src"));
        assert!(!under("../../src/a", "src"));
        assert!(under("../../src/a", "../../src"));
    }

    #[test]
    fn under_prefix_that_normalises_to_nothing_matches_nothing() {
        for prefix in ["", "/", "//", ".", "./", "./.", "src/.."] {
            assert!(!under("src/a", prefix), "{prefix:?}");
        }
    }

    #[test]
    fn under_folds_non_ascii_case() {
        assert!(under("TESTS/É.rs", "tests/é.rs"));
        assert!(under("données/x", "DONNÉES"));
        // Kelvin sign and long s fold to `k` and `s` on case-folding file systems.
        assert!(under(".hus\u{212A}y/pre-commit", ".husky"));
        assert!(under(".hu\u{017F}ky/pre-commit", ".husky"));
        // Capital sigma and final sigma, whatever follows them.
        assert!(under("a\u{3A3}/x", "A\u{3C2}"));
        assert!(!under("tests/è.rs", "tests/é.rs"));
    }

    #[test]
    fn denied_and_frozen_prefixes_with_redundant_separators_still_hit() {
        let r = PathRules {
            denied: s(&["infra//prod"]),
            frozen: s(&["config/./runner.json"]),
            tests: s(&["tests"]),
        };
        assert_eq!(
            r.denied_hits(&s(&["infra/prod/main.tf", "infra/dev/main.tf"])),
            s(&["infra/prod/main.tf"])
        );
        assert_eq!(
            r.green_violations(&s(&["config/runner.json", "src/a.rs"]), &[]),
            s(&["config/runner.json"])
        );
    }

    #[test]
    fn red_violations_accept_redundant_separators_but_stay_exact() {
        let r = PathRules {
            denied: Vec::new(),
            frozen: Vec::new(),
            tests: s(&["t//unit/"]),
        };
        let v = r.red_violations(&s(&["t/unit/a", "t/Unit/a", "t/units/a"]));
        assert_eq!(v, s(&["t/Unit/a", "t/units/a"]));
    }

    #[test]
    fn violations_keep_the_input_order() {
        let r = rules();
        let paths = s(&["tests/z.rs", "fixtures/m", "tests/a.rs"]);
        assert_eq!(r.green_violations(&paths, &[]), paths);
    }
}
