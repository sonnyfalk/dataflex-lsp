use std::ops::{Bound, RangeBounds};
use streaming_iterator::StreamingIterator;
use tower_lsp::lsp_types::SemanticToken;
use tree_sitter::{Point, Query, QueryCursor};

use super::*;
use index::{IndexSymbolType, MethodKind, StructSymbol, SymbolName};

pub struct SyntaxMap {
    lines: Vec<Line>,
}

#[derive(Debug, Eq, PartialEq)]
struct Line {
    tokens: Vec<SyntaxToken>,
}

#[derive(Debug, Eq, PartialEq)]
struct SyntaxToken {
    delta_start: u32,
    length: u32,
    kind: u32,
}

impl SyntaxToken {
    fn new(start: Point, end: Point, kind: u32, prev: Point, line: &str) -> Self {
        Self {
            delta_start: if start.row == prev.row {
                line[prev.column..start.column].utf16_count() as u32
            } else {
                line[..start.column].utf16_count() as u32
            },
            length: line[start.column..end.column].utf16_count() as u32,
            kind,
        }
    }
}

impl SyntaxMap {
    pub fn new(doc: &DataFlexDocument, index: &index::Index) -> Self {
        let lines = Self::generate_lines(doc, index);

        Self { lines }
    }

    pub fn get_all_tokens(&self) -> Vec<SemanticToken> {
        self.get_tokens_for_lines(0..self.lines.len())
    }

    pub fn get_tokens_for_lines(&self, line_range: impl RangeBounds<usize>) -> Vec<SemanticToken> {
        let line_range = match line_range.start_bound() {
            Bound::Included(start) => *start,
            Bound::Excluded(start) => start + 1,
            Bound::Unbounded => 0,
        }..match line_range.end_bound() {
            Bound::Included(end) => end + 1,
            Bound::Excluded(end) => *end,
            Bound::Unbounded => self.lines.len(),
        };

        let prev_row = if line_range.start > 0 {
            (0..line_range.start)
                .rev()
                .find(|i| !self.lines[*i].tokens.is_empty())
                .unwrap_or(0)
        } else {
            0
        };
        let row_offset = line_range.start;
        let (sem_tokens, _) = self.lines[line_range].iter().enumerate().fold(
            (Vec::new(), prev_row),
            |(sem_tokens, prev_row), (relative_row, line)| {
                line.tokens.iter().fold(
                    (sem_tokens, prev_row),
                    |(mut sem_tokens, prev_row), token| {
                        let row = row_offset + relative_row;
                        sem_tokens.push(SemanticToken {
                            delta_line: (row - prev_row) as u32,
                            delta_start: token.delta_start,
                            length: token.length,
                            token_type: token.kind,
                            token_modifiers_bitset: 0,
                        });
                        (sem_tokens, row)
                    },
                )
            },
        );
        sem_tokens
    }

    fn generate_lines(doc: &DataFlexDocument, index: &index::Index) -> Vec<Line> {
        let query = Query::new(
            &tree_sitter_dataflex::LANGUAGE.into(),
            tree_sitter_dataflex::HIGHLIGHTS_QUERY,
        )
        .expect("Error loading HIGHLIGHTS_QUERY");

        let mut query_cursor = QueryCursor::new();
        let captures = query_cursor.captures(
            &query,
            doc.root_node().unwrap(),
            doc.line_map.text_provider(),
        );
        let capture_names = query.capture_names();

        let mut lines = Vec::with_capacity(doc.line_count());
        lines.resize_with(doc.line_count(), || Line { tokens: Vec::new() });

        let (lines, _) = captures.fold(
            (lines, Point { row: 0, column: 0 }),
            |(lines, prev_pos), query_match| {
                query_match.0.captures.iter().fold(
                    (lines, prev_pos),
                    |(mut lines, prev_pos), capture| {
                        let start = capture.node.start_position();
                        let end = capture.node.end_position();
                        if start.row == end.row {
                            let line = doc
                                .line_map
                                .line_text_with_ending(start.row)
                                .unwrap_or_default();
                            let token = match capture_names[capture.index as usize] {
                                "keyword" => Some(SyntaxToken::new(start, end, 0, prev_pos, line)),
                                "entity.other.inherited-class" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_class(&name) {
                                        Some(SyntaxToken::new(start, end, 1, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.function.dataflex.send" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_method(&name, MethodKind::Msg) {
                                        Some(SyntaxToken::new(start, end, 2, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.function.dataflex.get" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_property(&name) {
                                        Some(SyntaxToken::new(start, end, 3, prev_pos, line))
                                    } else if index.is_known_method(&name, MethodKind::Get) {
                                        Some(SyntaxToken::new(start, end, 2, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.function.dataflex.set" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_property(&name)
                                        || index.is_known_method(&name, MethodKind::Set)
                                    {
                                        Some(SyntaxToken::new(start, end, 3, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.tag.object" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_object(&name) {
                                        Some(SyntaxToken::new(start, end, 4, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.tag.class" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_class(&name) {
                                        Some(SyntaxToken::new(start, end, 1, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.struct" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_struct(&name) {
                                        Some(SyntaxToken::new(start, end, 6, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.type" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_struct(&name) {
                                        Some(SyntaxToken::new(start, end, 6, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.function.dataflex.expr" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_property(&name) {
                                        Some(SyntaxToken::new(start, end, 3, prev_pos, line))
                                    } else if index.is_known_method(&name, MethodKind::Get) {
                                        Some(SyntaxToken::new(start, end, 2, prev_pos, line))
                                    } else if index.is_system_function(&name) {
                                        Some(SyntaxToken::new(start, end, 5, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name" => {
                                    let name =
                                        SymbolName::from(doc.line_map.text_in_range(start, end));
                                    if index.is_known_object(&name) {
                                        Some(SyntaxToken::new(start, end, 4, prev_pos, line))
                                    } else if index.is_known_alias_symbol(&name) {
                                        Some(SyntaxToken::new(start, end, 7, prev_pos, line))
                                    } else if index.is_known_dataflex_table(&name) {
                                        Some(SyntaxToken::new(start, end, 8, prev_pos, line))
                                    } else if index.is_known_entity(&name) {
                                        Some(SyntaxToken::new(start, end, 8, prev_pos, line))
                                    } else {
                                        None
                                    }
                                }
                                "entity.name.member" => {
                                    let postfix_expr_node = doc.cursor().and_then(|mut cursor| {
                                        (cursor.goto_descendant_node(&capture.node)
                                            && cursor.goto_enclosing_postfix_expression())
                                        .then_some(cursor.node())
                                    });
                                    if let Some(root_name) = postfix_expr_node
                                        .and_then(|n| n.child_by_field_name("name"))
                                        .map(|n| SymbolName::from(doc.line_map.text_for_node(&n)))
                                    {
                                        if let Some(table) = index
                                            .find_dataflex_table(&root_name)
                                            .map(|t| t.table)
                                            .next()
                                        {
                                            table
                                                .columns
                                                .contains(
                                                    &doc.line_map
                                                        .text_for_node(&capture.node)
                                                        .into(),
                                                )
                                                .then(|| {
                                                    SyntaxToken::new(start, end, 3, prev_pos, line)
                                                })
                                        } else if let Some(data_type) =
                                            reference_resolver::ReferenceResolver::new(doc, index)
                                                .resolve_object_entity_type(&root_name, start)
                                        {
                                            let name = SymbolName::from(
                                                doc.line_map.text_for_node(&capture.node),
                                            );
                                            index
                                                .find_struct(data_type.name())
                                                .filter_map(|struct_ref| {
                                                    index.resolve_symbol(struct_ref)
                                                })
                                                .filter_map(|index_symbol| {
                                                    StructSymbol::from_index_symbol(
                                                        index_symbol.symbol,
                                                    )
                                                })
                                                .flat_map(|struct_symbol| {
                                                    struct_symbol.members.iter()
                                                })
                                                .find(|member| member.name() == &name)
                                                .is_some()
                                                .then(|| {
                                                    SyntaxToken::new(start, end, 3, prev_pos, line)
                                                })
                                        } else if reference_resolver::ReferenceResolver::new(
                                            doc, index,
                                        )
                                        .resolve_reference(
                                            DocumentContext::DotMemberExpression,
                                            end,
                                        )
                                        .next()
                                        .is_some()
                                        {
                                            Some(SyntaxToken::new(start, end, 3, prev_pos, line))
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    }
                                }
                                _ => None,
                            };
                            if let Some(token) = token {
                                lines[start.row].tokens.push(token);
                                (lines, start)
                            } else {
                                (lines, prev_pos)
                            }
                        } else {
                            //FIXME: Break up multi-line tokens
                            (lines, prev_pos)
                        }
                    },
                )
            },
        );

        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lines() {
        let doc = DataFlexDocument::new(
            "test.pkg".into(),
            "Object oTest is a cTest\nEnd_Object\n",
            &index::Index::make_test_index(),
        );
        assert_eq!(
            doc.syntax_map.unwrap().lines,
            [
                Line {
                    tokens: vec![
                        SyntaxToken {
                            delta_start: 0,
                            length: 6,
                            kind: 0
                        },
                        SyntaxToken {
                            delta_start: 13,
                            length: 2,
                            kind: 0
                        },
                        SyntaxToken {
                            delta_start: 3,
                            length: 1,
                            kind: 0
                        }
                    ]
                },
                Line {
                    tokens: vec![SyntaxToken {
                        delta_start: 0,
                        length: 10,
                        kind: 0
                    }]
                },
                Line { tokens: vec![] }
            ]
        );
    }

    #[test]
    fn test_lines_utf16() {
        let doc = DataFlexDocument::new(
            "test.pkg".into(),
            "Move \"åäö\" to sValue\n",
            &index::Index::make_test_index(),
        );
        assert_eq!(
            doc.syntax_map.unwrap().lines,
            [
                Line {
                    tokens: vec![
                        SyntaxToken {
                            delta_start: 0,
                            length: 4,
                            kind: 0
                        },
                        SyntaxToken {
                            delta_start: 11,
                            length: 2,
                            kind: 0
                        }
                    ]
                },
                Line { tokens: vec![] }
            ]
        );
    }

    #[test]
    fn test_get_all_tokens() {
        let doc = DataFlexDocument::new(
            "test.pkg".into(),
            "Object oTest is a cTest\nEnd_Object\n",
            &index::Index::make_test_index(),
        );
        let tokens = doc.syntax_map.unwrap().get_all_tokens();
        assert_eq!(
            tokens,
            [
                SemanticToken {
                    delta_line: 0,
                    delta_start: 0,
                    length: 6,
                    token_type: 0,
                    token_modifiers_bitset: 0
                },
                SemanticToken {
                    delta_line: 0,
                    delta_start: 13,
                    length: 2,
                    token_type: 0,
                    token_modifiers_bitset: 0
                },
                SemanticToken {
                    delta_line: 0,
                    delta_start: 3,
                    length: 1,
                    token_type: 0,
                    token_modifiers_bitset: 0
                },
                SemanticToken {
                    delta_line: 1,
                    delta_start: 0,
                    length: 10,
                    token_type: 0,
                    token_modifiers_bitset: 0
                }
            ]
        );
    }

    #[test]
    fn test_get_tokens_for_lines() {
        let doc = DataFlexDocument::new(
            "test.pkg".into(),
            "Object oTest is a cTest\nEnd_Object\n",
            &index::Index::make_test_index(),
        );
        let syntax_map = doc.syntax_map.as_ref().unwrap();
        assert_eq!(
            syntax_map.get_tokens_for_lines(0..1),
            [
                SemanticToken {
                    delta_line: 0,
                    delta_start: 0,
                    length: 6,
                    token_type: 0,
                    token_modifiers_bitset: 0
                },
                SemanticToken {
                    delta_line: 0,
                    delta_start: 13,
                    length: 2,
                    token_type: 0,
                    token_modifiers_bitset: 0
                },
                SemanticToken {
                    delta_line: 0,
                    delta_start: 3,
                    length: 1,
                    token_type: 0,
                    token_modifiers_bitset: 0
                },
            ]
        );

        assert_eq!(
            syntax_map.get_tokens_for_lines(1..2),
            [SemanticToken {
                delta_line: 1,
                delta_start: 0,
                length: 10,
                token_type: 0,
                token_modifiers_bitset: 0
            }]
        );
    }
}
