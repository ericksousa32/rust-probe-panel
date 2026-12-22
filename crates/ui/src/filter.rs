//! Instant search logic, kept apart from rendering so it can be tested
//! without a display.

use crate::nav::{NavGroup, Section, TREE};
use crate::sheet::Entry;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Normalizes text for comparison: lowercase, canonically decomposed (NFD)
/// and without combining marks, so "cafe" finds "Café" however it is encoded.
pub fn normalize(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .nfd()
        .filter(|&c| !is_combining_mark(c))
        .collect()
}

/// Normalized search query. Every term (whitespace-separated) must appear in
/// the text, in any order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    terms: Vec<String>,
}

impl Query {
    pub fn new(raw: &str) -> Self {
        Self {
            terms: normalize(raw)
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// `true` if every term occurs in one of the texts.
    pub fn matches_any(&self, texts: &[&str]) -> bool {
        if self.is_empty() {
            return true;
        }
        let haystack = texts
            .iter()
            .map(|t| normalize(t))
            .collect::<Vec<_>>()
            .join(" ");
        self.terms
            .iter()
            .all(|term| haystack.contains(term.as_str()))
    }

    fn matches_section_name(&self, section: Section) -> bool {
        let mut texts = vec![section.label()];
        texts.extend_from_slice(section.keywords());
        // Each synonym is checked on its own, so "video adapter" does not match
        // pieces of different synonyms.
        texts.iter().any(|t| self.matches_any(&[t]))
    }

    pub fn matches_entry(&self, entry: &Entry) -> bool {
        self.matches_any(&[&entry.key, &entry.value])
    }
}

/// Tree group after filtering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleGroup {
    pub title: Option<&'static str>,
    pub sections: Vec<Section>,
}

/// A section is visible if its name/synonym matches or any of its items does.
pub fn section_visible(query: &Query, section: Section, entries: &[Entry]) -> bool {
    query.is_empty()
        || query.matches_section_name(section)
        || entries
            .iter()
            .any(|e| e.section == section && query.matches_entry(e))
}

/// Filters the tree. If a group title matches, the whole group is shown.
/// Groups with no visible sections are hidden.
pub fn filter_tree(tree: &[NavGroup], query: &Query, entries: &[Entry]) -> Vec<VisibleGroup> {
    tree.iter()
        .filter_map(|group| {
            let title_hit =
                !query.is_empty() && group.title.is_some_and(|title| query.matches_any(&[title]));
            let sections: Vec<Section> = group
                .sections
                .iter()
                .copied()
                .filter(|&s| title_hit || section_visible(query, s, entries))
                .collect();
            (!sections.is_empty()).then_some(VisibleGroup {
                title: group.title,
                sections,
            })
        })
        .collect()
}

/// Section to show for the current search: the selected one while it is still
/// in the filtered tree, otherwise the first one that is. The selection itself
/// is left alone, so clearing the search returns to it.
pub fn effective_section(groups: &[VisibleGroup], selected: Section) -> Option<Section> {
    let mut visible = groups.iter().flat_map(|g| g.sections.iter().copied());
    let first = visible.next()?;
    Some(if first == selected || visible.any(|s| s == selected) {
        selected
    } else {
        first
    })
}

/// Items of a section to display. If the query matched the section or its
/// group title, all of them are shown; otherwise only the matching items.
pub fn visible_entries<'a>(
    query: &Query,
    section: Section,
    entries: &'a [Entry],
) -> Vec<&'a Entry> {
    let group_hit = TREE.iter().any(|group| {
        group.sections.contains(&section)
            && group.title.is_some_and(|title| query.matches_any(&[title]))
    });
    let show_all = query.is_empty() || group_hit || query.matches_section_name(section);
    entries
        .iter()
        .filter(|e| e.section == section && (show_all || query.matches_entry(e)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mock, sheet};

    fn entries() -> Vec<Entry> {
        sheet::inventory_entries(&mock::inventory())
    }

    fn visible_sections(query: &str) -> Vec<Section> {
        filter_tree(TREE, &Query::new(query), &entries())
            .into_iter()
            .flat_map(|g| g.sections)
            .collect()
    }

    #[test]
    fn normalize_folds_case_and_accents() {
        assert_eq!(normalize("Café CRÈME Ñandú Ação"), "cafe creme nandu acao");
    }

    #[test]
    fn composed_and_decomposed_text_match() {
        let composed = "Caf\u{e9}";
        let decomposed = "Cafe\u{301}";
        assert!(Query::new(composed).matches_any(&[decomposed]));
        assert!(Query::new(decomposed).matches_any(&[composed]));
        assert_eq!(normalize(decomposed), "cafe");
    }

    #[test]
    fn empty_query_shows_whole_tree() {
        let all: Vec<Section> = TREE
            .iter()
            .flat_map(|g| g.sections.iter().copied())
            .collect();
        assert_eq!(visible_sections(""), all);
        assert_eq!(visible_sections("   "), all);
        assert_eq!(all.len(), 11);
    }

    #[test]
    fn matches_label_prefix_case_insensitive() {
        assert_eq!(visible_sections("mem"), vec![Section::Memory]);
    }

    #[test]
    fn matches_keyword() {
        assert_eq!(visible_sections("kernel"), vec![Section::Os]);
        assert!(visible_sections("temperature").contains(&Section::Sensors));
    }

    #[test]
    fn matches_item_value_inside_section() {
        // "DDR5" only exists as an item value in the Memory section.
        assert_eq!(visible_sections("ddr5"), vec![Section::Memory]);
        assert_eq!(visible_sections("pcie 4.0"), vec![Section::Storage]);
    }

    #[test]
    fn group_title_shows_all_children() {
        assert_eq!(
            visible_sections("tests"),
            vec![Section::Benchmarks, Section::Stress]
        );
    }

    #[test]
    fn no_match_hides_everything() {
        assert!(visible_sections("xyz-missing").is_empty());
    }

    #[test]
    fn visible_entries_filters_items_unless_section_name_matches() {
        let entries = entries();
        let q = Query::new("ddr5");
        let rows = visible_entries(&q, Section::Memory, &entries);
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|e| e.value.contains("DDR5")));

        let all_memory = entries
            .iter()
            .filter(|e| e.section == Section::Memory)
            .count();
        let by_name = visible_entries(&Query::new("MEMORY"), Section::Memory, &entries);
        assert_eq!(by_name.len(), all_memory);
    }

    #[test]
    fn hidden_selection_falls_back_to_first_visible_section() {
        let effective = |query: &str, selected| {
            let groups = filter_tree(TREE, &Query::new(query), &entries());
            effective_section(&groups, selected)
        };
        assert_eq!(effective("ddr5", Section::Summary), Some(Section::Memory));
        assert_eq!(effective("", Section::Gpu), Some(Section::Gpu));
        assert_eq!(effective("tests", Section::Stress), Some(Section::Stress));
        assert_eq!(effective("xyz-missing", Section::Cpu), None);
    }

    #[test]
    fn group_title_match_keeps_the_rows() {
        let entries = entries();
        let rows = visible_entries(&Query::new("hardware"), Section::Memory, &entries);
        assert!(!rows.is_empty());
    }

    #[test]
    fn multiple_terms_must_all_match() {
        let entries = entries();
        let rows = visible_entries(&Query::new("bios version"), Section::Board, &entries);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, "BIOS · Version");
    }
}
