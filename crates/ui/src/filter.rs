//! Lógica da busca instantânea, separada da renderização para ser testável
//! sem display.

use crate::nav::{NavGroup, Section};
use crate::sheet::Entry;

/// Normaliza texto para comparação: minúsculas e sem acentos comuns do
/// português, para que "memoria" encontre "Memória".
pub fn normalize(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// Consulta de busca já normalizada. Todos os termos (separados por espaço)
/// precisam aparecer no texto, em qualquer ordem.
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

    /// `true` se todos os termos ocorrem em algum dos textos.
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
        // Cada sinônimo é avaliado sozinho, para "placa video" não casar
        // pedaços de sinônimos diferentes.
        texts.iter().any(|t| self.matches_any(&[t]))
    }

    pub fn matches_entry(&self, entry: &Entry) -> bool {
        self.matches_any(&[&entry.key, &entry.value])
    }
}

/// Grupo da árvore após o filtro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleGroup {
    pub title: Option<&'static str>,
    pub sections: Vec<Section>,
}

/// Seção visível se o nome/sinônimo casar ou se algum item dela casar.
pub fn section_visible(query: &Query, section: Section, entries: &[Entry]) -> bool {
    query.is_empty()
        || query.matches_section_name(section)
        || entries
            .iter()
            .any(|e| e.section == section && query.matches_entry(e))
}

/// Filtra a árvore. Se o título do grupo casar, o grupo aparece inteiro.
/// Grupos sem seções visíveis somem.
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

/// Itens de uma seção a exibir. Se a busca casou com o nome da seção, todos
/// aparecem; caso contrário, só os itens que casam.
pub fn visible_entries<'a>(
    query: &Query,
    section: Section,
    entries: &'a [Entry],
) -> Vec<&'a Entry> {
    let show_all = query.is_empty() || query.matches_section_name(section);
    entries
        .iter()
        .filter(|e| e.section == section && (show_all || query.matches_entry(e)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::TREE;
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
        assert_eq!(normalize("Memória Placa-Mãe ÇÃO"), "memoria placa-mae cao");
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
    fn matches_label_without_accent() {
        assert_eq!(visible_sections("memoria"), vec![Section::Memory]);
    }

    #[test]
    fn matches_keyword() {
        assert_eq!(visible_sections("kernel"), vec![Section::Os]);
        assert!(visible_sections("temperatura").contains(&Section::Sensors));
    }

    #[test]
    fn matches_item_value_inside_section() {
        // "DDR5" só existe como valor de item da seção Memória.
        assert_eq!(visible_sections("ddr5"), vec![Section::Memory]);
        assert_eq!(visible_sections("pcie 4.0"), vec![Section::Storage]);
    }

    #[test]
    fn group_title_shows_all_children() {
        assert_eq!(
            visible_sections("testes"),
            vec![Section::Benchmarks, Section::Stress]
        );
    }

    #[test]
    fn no_match_hides_everything() {
        assert!(visible_sections("xyz-inexistente").is_empty());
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
        let by_name = visible_entries(&Query::new("memória"), Section::Memory, &entries);
        assert_eq!(by_name.len(), all_memory);
    }

    #[test]
    fn multiple_terms_must_all_match() {
        let entries = entries();
        let rows = visible_entries(&Query::new("bios versao"), Section::Board, &entries);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, "BIOS · Versão");
    }
}
