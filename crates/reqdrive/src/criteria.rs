//! The criterion check: every acceptance-criterion id must appear in the lines the
//! tests commit added.

/// Lines of a `git diff -U0` that were added, without the leading `+` and any trailing `\r`.
/// The `+++` file header is not an added line.
pub fn added_lines(diff_u0: &str) -> String {
    let mut out = Vec::new();
    let mut prev = "";
    // Every content line of a hunk starts with `+`, `-`, ` ` or `\`, so `@@ ` and `diff --git `
    // at the start of a line are always the diff's own.
    let mut in_hunk = false;
    for l in diff_u0.lines() {
        if l.starts_with("@@ ") {
            in_hunk = true;
        } else if l.starts_with("diff --git ") {
            in_hunk = false;
        }
        // A real file header is `+++ ` right after `--- `, before the file's first hunk. Inside
        // a hunk the same pair is a removed `-- x` and an added `++i;`.
        let header = !in_hunk && l.starts_with("+++") && prev.starts_with("--- ");
        if l.starts_with('+') && !header {
            out.push(l[1..].trim_end_matches('\r'));
        }
        prev = l;
    }
    out.join("\n")
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn contains_word(hay: &str, needle: &str) -> bool {
    let h = hay.as_bytes();
    let mut from = 0;
    while let Some(offset) = hay[from..].find(needle) {
        let i = from + offset;
        let before_ok = i == 0 || !is_word(h[i - 1]);
        let after_ok = h.get(i + needle.len()).is_none_or(|b| !is_word(*b));
        if before_ok && after_ok {
            return true;
        }
        // On by one char, not by the match: `1.1` occurs in `v1.1.1` only as an overlap.
        match hay[i..].chars().next() {
            Some(c) => from = i + c.len_utf8(),
            None => return false,
        }
    }
    false
}

/// The ids that do not occur in `added`. An id occurs when neither neighbour is an ASCII
/// alphanumeric or `_` (the `grep -w` rule), so `AC-10` does not satisfy `AC-1`.
pub fn missing_ids(added: &str, ids: &[String]) -> Vec<String> {
    ids.iter()
        .filter(|id| !contains_word(added, id))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac10_does_not_satisfy_ac1() {
        assert_eq!(
            missing_ids("covers AC-10", &["AC-1".to_string()]),
            vec!["AC-1".to_string()]
        );
    }

    #[test]
    fn id_at_line_end_with_crlf() {
        let added = added_lines("+test AC-2\r\n");
        assert!(missing_ids(&added, &["AC-2".to_string()]).is_empty());
    }

    #[test]
    fn added_line_starting_with_plus_plus_is_kept() {
        let diff = "--- a/t.c\n+++ b/t.c\n@@ -1 +1 @@\n-x\n+++i; // AC-3\n";
        let added = added_lines(diff);
        assert_eq!(added, "++i; // AC-3");
        assert!(missing_ids(&added, &["AC-3".to_string()]).is_empty());
    }

    #[test]
    fn plus_plus_plus_header_ignored() {
        let diff = "--- a/t.rs\n+++ b/t.rs\n@@ -0,0 +1 @@\n+// AC-3\n";
        let added = added_lines(diff);
        assert_eq!(added, "// AC-3");
        assert!(!added.contains("b/t.rs"));
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn added_plus_plus_after_a_removed_dash_dash_line_is_kept() {
        let diff = "diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1 +1 @@\n\
                    --- old comment\n+++i; AC-4\n";
        let added = added_lines(diff);
        assert_eq!(added, "++i; AC-4");
        assert!(missing_ids(&added, &ids(&["AC-4"])).is_empty());
    }

    #[test]
    fn headers_of_every_file_are_ignored() {
        // A criterion id in a file name is not an added line.
        let diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -0,0 +1 @@\n+one\n\
                    diff --git a/AC-9.rs b/AC-9.rs\nnew file mode 100644\n--- /dev/null\n\
                    +++ b/AC-9.rs\n@@ -0,0 +1 @@\n+two\n\\ No newline at end of file\n";
        let added = added_lines(diff);
        assert_eq!(added, "one\ntwo");
        assert_eq!(missing_ids(&added, &ids(&["AC-9"])), ids(&["AC-9"]));
    }

    #[test]
    fn removed_and_context_lines_do_not_count() {
        let diff = "@@ -1,2 +1,2 @@ fn ac() { // AC-1\n-// AC-2\n // AC-3\n+// AC-4\n";
        let added = added_lines(diff);
        assert_eq!(added, "// AC-4");
        let all = ids(&["AC-1", "AC-2", "AC-3", "AC-4"]);
        assert_eq!(missing_ids(&added, &all), all[..3]);
    }

    #[test]
    fn self_overlapping_id_is_found() {
        assert!(missing_ids("v1.1.1", &ids(&["1.1"])).is_empty());
        assert!(missing_ids("XA-A-A", &ids(&["A-A"])).is_empty());
        assert_eq!(missing_ids("v1.1.1x", &ids(&["1.1"])), ids(&["1.1"]));
    }

    #[test]
    fn word_check_is_safe_beside_multibyte_text() {
        assert!(missing_ids("é✓AC-1✓é", &ids(&["AC-1"])).is_empty());
        assert!(missing_ids("aéé é", &ids(&["é"])).is_empty());
        assert_eq!(missing_ids("", &ids(&["AC-1"])), ids(&["AC-1"]));
        // An empty id cannot pass validation, but must not loop.
        assert_eq!(missing_ids("ab", &ids(&[""])), ids(&[""]));
    }

    #[test]
    fn missing_ids_keep_the_work_order_order() {
        assert_eq!(
            missing_ids("AC-2", &ids(&["AC-3", "AC-2", "AC-1"])),
            ids(&["AC-3", "AC-1"])
        );
    }
}
