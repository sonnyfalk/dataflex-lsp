use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use multimap::MultiMap;
use rayon::prelude::*;
use serde::Deserialize;
use streaming_iterator::StreamingIterator;
use strum::EnumString;

mod dataflex_config;
mod index_file;
mod index_symbol;
mod indexer;
mod lookup_tables;
mod symbols_diff;
mod workspace;

pub use index_symbol::*;

pub use dataflex_config::{DataFlexConfig, DataFlexVersion};
pub use indexer::{Indexer, IndexerObserver, IndexerState};
pub use workspace::WorkspaceInfo;

pub use index_file::{DataFlexTable, IndexFile, IndexFileRef, QualifiedDataFlexTableRef};

use lookup_tables::LookupTables;

#[derive(Debug)]
pub struct Index {
    workspace: WorkspaceInfo,
    system_data: SystemData,
    files: MultiMap<IndexFileRef, IndexFile>,
    lookup_tables: LookupTables,
    updated_file_count: usize,
}

#[derive(Clone)]
pub struct IndexRef {
    index: std::sync::Arc<std::sync::RwLock<Index>>,
}

pub type ReadableIndexRef<'a> = std::sync::RwLockReadGuard<'a, Index>;
pub type WriteableIndexRef<'a> = std::sync::RwLockWriteGuard<'a, Index>;

#[derive(Debug, Deserialize)]
struct SystemData {
    types: Vec<SymbolName>,
    commands: Vec<SymbolName>,
    functions: HashMap<SymbolName, Vec<SystemFunction>>,
}

#[derive(Debug, Deserialize)]
pub struct SystemFunction {
    pub signature: String,
    pub description: String,
}

impl Index {
    pub fn new(workspace: WorkspaceInfo) -> Self {
        Self {
            workspace,
            system_data: serde_json::from_str(include_str!("index/system_data.json")).unwrap(),
            files: MultiMap::new(),
            lookup_tables: LookupTables::new(),
            updated_file_count: 0,
        }
    }

    pub fn workspace(&self) -> &WorkspaceInfo {
        &self.workspace
    }

    pub fn find_class(&self, name: &SymbolName) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .class_lookup_table()
            .get_vec(name)
            .into_iter()
            .flatten()
    }

    pub fn is_known_class(&self, name: &SymbolName) -> bool {
        self.lookup_tables.class_lookup_table().get(name).is_some()
    }

    pub fn all_known_classes(&self) -> Vec<SymbolName> {
        self.lookup_tables
            .class_lookup_table()
            .keys()
            .cloned()
            .collect()
    }

    pub fn is_known_property(&self, name: &SymbolName) -> bool {
        self.lookup_tables
            .property_lookup_table()
            .get(name)
            .is_some()
    }

    pub fn all_known_properties(&self) -> Vec<SymbolName> {
        self.lookup_tables
            .property_lookup_table()
            .keys()
            .cloned()
            .collect()
    }

    pub fn find_properties(
        &self,
        name: &SymbolName,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .property_lookup_table()
            .get_vec(name)
            .into_iter()
            .flatten()
    }

    pub fn is_known_method(&self, name: &SymbolName, kind: MethodKind) -> bool {
        self.lookup_tables
            .method_lookup_table(kind)
            .get(name)
            .is_some()
    }

    pub fn all_known_methods(&self, kind: MethodKind) -> Vec<SymbolName> {
        self.lookup_tables
            .method_lookup_table(kind)
            .keys()
            .cloned()
            .collect()
    }

    pub fn find_methods(
        &self,
        name: &SymbolName,
        kind: MethodKind,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .method_lookup_table(kind)
            .get_vec(name)
            .into_iter()
            .flatten()
    }

    pub fn find_members(
        &self,
        name: &SymbolName,
        kind: MethodKind,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        let methods = self.find_methods(name, kind);
        let properties = match kind {
            MethodKind::Get | MethodKind::Set => Some(self.find_properties(name)),
            MethodKind::Msg => None,
        };
        methods.chain(properties.into_iter().flatten())
    }

    pub fn is_known_object(&self, name: &SymbolName) -> bool {
        self.lookup_tables.object_lookup_table().get(name).is_some()
    }

    pub fn all_object_symbols(&self) -> impl Iterator<Item = &Vec<IndexSymbolRef>> {
        self.lookup_tables
            .object_lookup_table()
            .iter_all()
            .map(|(_, symbols)| symbols)
    }

    pub fn find_objects(
        &self,
        name: &SymbolName,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .object_lookup_table()
            .get_vec(name)
            .into_iter()
            .flatten()
    }

    pub fn all_known_global_variables(&self) -> Vec<SymbolName> {
        self.lookup_tables
            .global_variable_lookup_table()
            .keys()
            .cloned()
            .collect()
    }

    pub fn find_global_variables(
        &self,
        name: &SymbolName,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .global_variable_lookup_table()
            .get_vec(name)
            .into_iter()
            .flatten()
    }

    pub fn is_known_alias_symbol(&self, name: &SymbolName) -> bool {
        self.lookup_tables.alias_lookup_table().get(name).is_some()
    }

    pub fn all_known_alias_symbols(&self) -> Vec<SymbolName> {
        self.lookup_tables
            .alias_lookup_table()
            .keys()
            .cloned()
            .collect()
    }

    pub fn find_alias_symbols(
        &self,
        name: &SymbolName,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .alias_lookup_table()
            .get_vec(name)
            .into_iter()
            .flatten()
    }

    pub fn find_struct(
        &self,
        name: &SymbolName,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .struct_lookup_table()
            .get_vec(name)
            .into_iter()
            .chain(
                self.lookup_tables
                    .entity_lookup_table()
                    .get_vec(name)
                    .into_iter(),
            )
            .flatten()
    }

    pub fn is_known_struct(&self, name: &SymbolName) -> bool {
        self.lookup_tables.struct_lookup_table().get(name).is_some()
            || self.lookup_tables.entity_lookup_table().get(name).is_some()
    }

    pub fn all_known_structs(&self) -> Vec<SymbolName> {
        self.lookup_tables
            .struct_lookup_table()
            .keys()
            .chain(self.lookup_tables.entity_lookup_table().keys())
            .cloned()
            .collect()
    }

    pub fn find_entity(
        &self,
        name: &SymbolName,
    ) -> impl Iterator<Item = &IndexSymbolRef> + use<'_> {
        self.lookup_tables
            .entity_lookup_table()
            .get_vec(name)
            .into_iter()
            .flatten()
    }

    pub fn is_known_entity(&self, name: &SymbolName) -> bool {
        self.lookup_tables.entity_lookup_table().get(name).is_some()
    }

    pub fn all_known_entities(&self) -> Vec<SymbolName> {
        self.lookup_tables
            .entity_lookup_table()
            .keys()
            .cloned()
            .collect()
    }

    pub fn find_dataflex_table(
        &self,
        name: &SymbolName,
    ) -> impl Iterator<Item = QualifiedDataFlexTableRef<'_>> + use<'_> {
        self.lookup_tables
            .dataflex_table_lookup_table()
            .get_vec(&name)
            .into_iter()
            .flatten()
            .filter_map(|file_path| self.index_file(file_path))
            .flat_map(|index_file| {
                index_file.tables.as_deref().into_iter().flat_map(|t| {
                    t.iter().map(|t| QualifiedDataFlexTableRef {
                        file: index_file,
                        table: t,
                    })
                })
            })
    }

    pub fn is_known_dataflex_table(&self, name: &SymbolName) -> bool {
        self.lookup_tables
            .dataflex_table_lookup_table()
            .get(name)
            .is_some()
    }

    pub fn all_known_dataflex_tables(&self) -> Vec<SymbolName> {
        self.lookup_tables
            .dataflex_table_lookup_table()
            .keys()
            .cloned()
            .collect()
    }

    pub fn find_file_path(&self, file: &IndexFileRef) -> impl Iterator<Item = &PathBuf> {
        self.files
            .get_vec(file)
            .into_iter()
            .flatten()
            .map(|index_file| &index_file.path)
    }

    pub fn all_known_files(&self) -> Vec<IndexFileRef> {
        self.files.keys().cloned().collect()
    }

    pub fn find_system_function(&self, name: &SymbolName) -> impl Iterator<Item = &SystemFunction> {
        self.system_data.functions.get(name).into_iter().flatten()
    }

    pub fn is_system_function(&self, name: &SymbolName) -> bool {
        self.system_data.functions.contains_key(name)
    }

    pub fn all_system_functions(&self) -> impl Iterator<Item = &SymbolName> {
        self.system_data.functions.keys()
    }

    pub fn all_commands(&self) -> impl Iterator<Item = &SymbolName> {
        self.system_data.commands.iter()
    }

    pub fn all_system_types(&self) -> impl Iterator<Item = &SymbolName> {
        self.system_data.types.iter()
    }

    pub fn matching_symbols<'a>(&'a self, query: &str) -> IndexSymbolIter<'a> {
        let symbols: Vec<QualifiedIndexSymbol<'a>> = self
            .files
            .flat_iter()
            .flat_map(|(_, index_file)| {
                let symbols: Vec<QualifiedIndexSymbol<'_>> = index_file
                    .symbols
                    .par_iter()
                    .flat_map(|s| rayon::iter::walk_tree(s, |s| s.children()))
                    .map(|s| QualifiedIndexSymbol {
                        file: index_file,
                        symbol: s,
                    })
                    .collect();
                symbols
            })
            .collect();

        let names: Vec<&str> = symbols.iter().map(|s| s.symbol.name().as_ref()).collect();
        let config = frizbee::Config::default().casing(frizbee::CaseMatching::Ignore);
        let mut matcher = frizbee::Matcher::new(query, &config);
        let matches = matcher.match_list_parallel(&names, 0);

        IndexSymbolIter::new(matches.into_iter().map(move |m| symbols[m.index as usize]))
    }

    pub fn top_level_class_and_object_symbols<'a>(&'a self) -> IndexSymbolIter<'a> {
        IndexSymbolIter::new(self.files.flat_iter().flat_map(|(_, index_file)| {
            let symbols: Vec<QualifiedIndexSymbol<'_>> = index_file
                .symbols
                .par_iter()
                .filter(|s| matches!(s, IndexSymbol::Class(_) | IndexSymbol::Object(_)))
                .map(|s| QualifiedIndexSymbol {
                    file: index_file,
                    symbol: s,
                })
                .collect();
            symbols.into_iter()
        }))
    }

    pub fn associated_meta_tags<'a>(
        &'a self,
        tag_name: SymbolName,
        qualified_symbol: QualifiedIndexSymbol<'a>,
    ) -> impl Iterator<Item = &'a MetadataTag> {
        let symbol_with_tag = match qualified_symbol.symbol {
            IndexSymbol::Class(_) | IndexSymbol::Object(_) => self
                .class_hierarchy(qualified_symbol)
                .find(|c| c.symbol.metadata_tags().any(|tag| tag.name == tag_name))
                .map(|c| c.symbol),
            IndexSymbol::Method(_) | IndexSymbol::Property(_) => {
                if qualified_symbol
                    .symbol
                    .metadata_tags()
                    .any(|tag| tag.name == tag_name)
                {
                    Some(qualified_symbol.symbol)
                } else if let Some(class_symbol) = qualified_symbol.parent_symbol() {
                    // TODO: Check class overrides property tag
                    let name = qualified_symbol.symbol.name();
                    self.class_hierarchy(class_symbol)
                        .skip(1)
                        .filter_map(|c| c.symbol.child(name))
                        .find(|s| s.metadata_tags().any(|tag| tag.name == tag_name))
                } else {
                    None
                }
            }
            IndexSymbol::Struct(_)
            | IndexSymbol::Entity(_)
            | IndexSymbol::Variable(_)
            | IndexSymbol::Alias(_) => Some(qualified_symbol.symbol),
        };

        symbol_with_tag
            .into_iter()
            .flat_map(|symbol| symbol.metadata_tags())
            .filter(move |tag| tag.name == tag_name)
    }

    pub fn class_hierarchy<'a>(
        &'a self,
        class: QualifiedIndexSymbol<'a>,
    ) -> ClassHierarchyIter<'a> {
        ClassHierarchyIter {
            index: self,
            current: Some(class),
            mixins: Default::default(),
        }
    }

    pub fn inherited_class_members<'a>(
        &'a self,
        class: QualifiedIndexSymbol<'a>,
        kind: MethodKind,
    ) -> IndexSymbolIter<'a> {
        let mut dedup_set: HashSet<&SymbolName> = HashSet::new();
        IndexSymbolIter::new(
            self.class_hierarchy(class)
                .flat_map(|c| c.children())
                .filter(move |m| {
                    MethodSymbol::from_index_symbol(m.symbol).is_some_and(|m| m.kind == kind)
                        || VariableSymbol::from_index_symbol(m.symbol)
                            .is_some_and(|_| kind == MethodKind::Get || kind == MethodKind::Set)
                })
                .filter(move |m| dedup_set.insert(m.symbol.name())),
        )
    }

    pub fn resolve_symbol(&self, symbol_ref: &IndexSymbolRef) -> Option<QualifiedIndexSymbol<'_>> {
        if let Some(index_file) = self.index_file(&symbol_ref.file_path) {
            index_file
                .resolve(&symbol_ref.symbol_path)
                .map(|index_symbol| QualifiedIndexSymbol {
                    file: index_file,
                    symbol: index_symbol,
                })
        } else {
            None
        }
    }

    fn index_file(&self, file_path: &PathBuf) -> Option<&IndexFile> {
        self.files
            .get_vec(&IndexFileRef::from(file_path))
            .and_then(|index_files| {
                index_files
                    .iter()
                    .find(|index_file| index_file.path == *file_path)
            })
    }
}

pub struct ClassHierarchyIter<'a> {
    index: &'a Index,
    current: Option<QualifiedIndexSymbol<'a>>,
    mixins: core::slice::Iter<'a, SymbolName>,
}

impl<'a> Iterator for ClassHierarchyIter<'a> {
    type Item = QualifiedIndexSymbol<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(mixin) = self
            .mixins
            .next()
            .and_then(|class_name| self.index.find_class(class_name).next())
            .and_then(|symbol_ref| self.index.resolve_symbol(symbol_ref))
        {
            Some(mixin)
        } else {
            self.mixins = self
                .current
                .as_ref()
                .and_then(|qualified_symbol| {
                    ClassSymbol::from_index_symbol(qualified_symbol.symbol)
                })
                .map(|class| class.mixins.iter())
                .unwrap_or_default();
            let next = self
                .current
                .as_ref()
                .and_then(|qualified_symbol| {
                    ClassSymbol::from_index_symbol(qualified_symbol.symbol)
                })
                .and_then(|class| self.index.find_class(&class.superclass).next())
                .and_then(|symbol_ref| self.index.resolve_symbol(symbol_ref));
            if let Some(next) = next {
                self.current.replace(next)
            } else {
                self.current.take()
            }
        }
    }
}

pub struct IndexSymbolIter<'a> {
    inner: Box<dyn Iterator<Item = QualifiedIndexSymbol<'a>> + 'a>,
}

impl<'a> IndexSymbolIter<'a> {
    pub fn new(inner: impl Iterator<Item = QualifiedIndexSymbol<'a>> + 'a) -> Self {
        Self {
            inner: Box::new(inner),
        }
    }

    pub fn empty() -> Self {
        Self::new(std::iter::empty())
    }
}

impl<'a> Iterator for IndexSymbolIter<'a> {
    type Item = QualifiedIndexSymbol<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }
}

impl IndexRef {
    pub fn new(index: Index) -> Self {
        Self {
            index: std::sync::Arc::new(std::sync::RwLock::new(index)),
        }
    }

    pub fn get(&self) -> ReadableIndexRef<'_> {
        self.index
            .read()
            .expect("unable to acquire index read lock")
    }

    pub fn get_mut(&self) -> WriteableIndexRef<'_> {
        self.index
            .write()
            .expect("unable to acquire index write lock")
    }
}

impl SystemFunction {
    pub fn parameters(&self) -> impl Iterator<Item = &str> {
        self.signature
            .split_once('(')
            .and_then(|(_, parameters)| parameters.rsplit_once(')'))
            .map(|(parameters, _)| parameters)
            .into_iter()
            .flat_map(|parameters| parameters.split(','))
            .map(|parameter| parameter.trim())
    }
}

#[cfg(test)]
impl Index {
    pub fn make_test_index() -> Self {
        Self::new(WorkspaceInfo::new())
    }
}

#[cfg(test)]
impl IndexRef {
    pub fn make_test_index_ref() -> Self {
        Self::new(Index::make_test_index())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_class() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\nEnd_Class\n",
            "test.pkg".into(),
            &index_ref,
        );

        assert_eq!(
            format!(
                "{:?}",
                index_ref.get().find_class(&"cMyClass".into()).next()
            ),
            "Some(IndexSymbolRef { file_path: \"test.pkg\", symbol_path: SymbolPath(\"cMyClass\") })"
        );
    }

    #[test]
    fn test_find_class_case_insensitive() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\nEnd_Class\n",
            "test.pkg".into(),
            &index_ref,
        );

        assert_eq!(
            format!(
                "{:?}",
                index_ref.get().find_class(&"cmyclass".into()).next()
            ),
            "Some(IndexSymbolRef { file_path: \"test.pkg\", symbol_path: SymbolPath(\"cMyClass\") })"
        );
    }

    #[test]
    fn test_find_multiple_classes() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\nEnd_Class\n",
            "First/cMyClass.pkg".into(),
            &index_ref,
        );
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\nEnd_Class\n",
            "Second/cMyClass.pkg".into(),
            &index_ref,
        );

        let index = index_ref.get();
        let mut classes = index.find_class(&"cMyClass".into());
        assert_eq!(
            format!("{:?}", classes.next()),
            "Some(IndexSymbolRef { file_path: \"First/cMyClass.pkg\", symbol_path: SymbolPath(\"cMyClass\") })"
        );
        assert_eq!(
            format!("{:?}", classes.next()),
            "Some(IndexSymbolRef { file_path: \"Second/cMyClass.pkg\", symbol_path: SymbolPath(\"cMyClass\") })"
        );
        assert_eq!(format!("{:?}", classes.next()), "None");
    }

    #[test]
    fn test_matching_symbols_case_insensitive_prefix() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\nEnd_Class\n",
            "test.pkg".into(),
            &index_ref,
        );

        let index = index_ref.get();
        assert_eq!(index.matching_symbols("cmyc").count(), 1);
        assert_eq!(index.matching_symbols("CMYCLASS").count(), 1);
        assert_eq!(index.matching_symbols("cMyClass").count(), 1);
        assert_eq!(index.matching_symbols("cMyClassX").count(), 0);
    }

    #[test]
    fn test_matching_symbols_fuzzy() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\n    Procedure SayHello\n    End_Procedure\nEnd_Class\n",
            "test.pkg".into(),
            &index_ref,
        );

        let index = index_ref.get();
        assert_eq!(index.matching_symbols("mcls").count(), 1);
        assert_eq!(index.matching_symbols("SAYHLO").count(), 1);
        assert_eq!(index.matching_symbols("hello").count(), 1);
        assert_eq!(index.matching_symbols("xyz").count(), 0);
    }

    #[test]
    fn test_find_methods() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\n    Procedure SayHello\n    End_Procedure\nEnd_Class\n",
            "test.pkg".into(),
            &index_ref,
        );

        assert_eq!(
            format!(
                "{:?}",
                index_ref
                    .get()
                    .find_methods(&"SayHello".into(), MethodKind::Msg)
                    .next()
            ),
            "Some(IndexSymbolRef { file_path: \"test.pkg\", symbol_path: SymbolPath(\"cMyClass.SayHello\") })"
        );
    }

    #[test]
    fn test_find_properties() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyClass is a cBaseClass\n    Procedure Construct_Object\n        Property Integer piTest 0\n    End_Procedure\nEnd_Class\n",
            "test.pkg".into(),
            &index_ref,
        );

        assert_eq!(
            format!(
                "{:?}",
                index_ref.get().find_properties(&"piTest".into()).next()
            ),
            "Some(IndexSymbolRef { file_path: \"test.pkg\", symbol_path: SymbolPath(\"cMyClass.piTest\") })"
        );
    }

    #[test]
    fn test_class_hierarchy() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            "Class cMyBaseClass is a cBaseClass\nEnd_Class\nClass cMySubClass is a cMyBaseClass\nEnd_Class\n",
            "test.pkg".into(),
            &index_ref,
        );
        let index = index_ref.get();
        let class = index
            .find_class(&"cMySubClass".into())
            .next()
            .and_then(|symbol_ref| index.resolve_symbol(symbol_ref))
            .unwrap();

        let mut class_hierarchy = index.class_hierarchy(class);
        assert_eq!(
            format!("{:?}", class_hierarchy.next()),
            "Some(QualifiedIndexSymbol { file.path: \"test.pkg\", symbol: Class(ClassSymbol { location: SourceLocation { line: 2, column: 6 }, range: SourceRange { start: SourceLocation { line: 2, column: 0 }, end: SourceLocation { line: 3, column: 9 } }, symbol_path: SymbolPath(\"cMySubClass\"), superclass: SymbolName(\"cMyBaseClass\"), mixins: [], members: [], metadata: [] }) })"
        );
        assert_eq!(
            format!("{:?}", class_hierarchy.next()),
            "Some(QualifiedIndexSymbol { file.path: \"test.pkg\", symbol: Class(ClassSymbol { location: SourceLocation { line: 0, column: 6 }, range: SourceRange { start: SourceLocation { line: 0, column: 0 }, end: SourceLocation { line: 1, column: 9 } }, symbol_path: SymbolPath(\"cMyBaseClass\"), superclass: SymbolName(\"cBaseClass\"), mixins: [], members: [], metadata: [] }) })"
        );
        assert_eq!(format!("{:?}", class_hierarchy.next()), "None");
    }

    #[test]
    fn test_class_hierarchy_with_mixins() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            r#"
Class cMyMixin is a cMixin
End_Class

Class cMyOtherMixin is a cMixin
End_Class

Class cMyBaseClass is a cBaseClass
    Import_Class_Protocol cMyMixin
End_Class


Class cMySubClass is a cMyBaseClass
    Import_Class_Protocol cMyOtherMixin
End_Class
            "#,
            "test.pkg".into(),
            &index_ref,
        );
        let index = index_ref.get();
        let class = index
            .find_class(&"cMySubClass".into())
            .next()
            .and_then(|symbol_ref| index.resolve_symbol(symbol_ref))
            .unwrap();

        let mut class_hierarchy = index.class_hierarchy(class);
        assert_eq!(
            format!("{:?}", class_hierarchy.next()),
            "Some(QualifiedIndexSymbol { file.path: \"test.pkg\", symbol: Class(ClassSymbol { location: SourceLocation { line: 12, column: 6 }, range: SourceRange { start: SourceLocation { line: 12, column: 0 }, end: SourceLocation { line: 14, column: 9 } }, symbol_path: SymbolPath(\"cMySubClass\"), superclass: SymbolName(\"cMyBaseClass\"), mixins: [SymbolName(\"cMyOtherMixin\")], members: [], metadata: [] }) })"
        );
        assert_eq!(
            format!("{:?}", class_hierarchy.next()),
            "Some(QualifiedIndexSymbol { file.path: \"test.pkg\", symbol: Class(ClassSymbol { location: SourceLocation { line: 4, column: 6 }, range: SourceRange { start: SourceLocation { line: 4, column: 0 }, end: SourceLocation { line: 5, column: 9 } }, symbol_path: SymbolPath(\"cMyOtherMixin\"), superclass: SymbolName(\"cMixin\"), mixins: [], members: [], metadata: [] }) })"
        );
        assert_eq!(
            format!("{:?}", class_hierarchy.next()),
            "Some(QualifiedIndexSymbol { file.path: \"test.pkg\", symbol: Class(ClassSymbol { location: SourceLocation { line: 7, column: 6 }, range: SourceRange { start: SourceLocation { line: 7, column: 0 }, end: SourceLocation { line: 9, column: 9 } }, symbol_path: SymbolPath(\"cMyBaseClass\"), superclass: SymbolName(\"cBaseClass\"), mixins: [SymbolName(\"cMyMixin\")], members: [], metadata: [] }) })"
        );
        assert_eq!(
            format!("{:?}", class_hierarchy.next()),
            "Some(QualifiedIndexSymbol { file.path: \"test.pkg\", symbol: Class(ClassSymbol { location: SourceLocation { line: 1, column: 6 }, range: SourceRange { start: SourceLocation { line: 1, column: 0 }, end: SourceLocation { line: 2, column: 9 } }, symbol_path: SymbolPath(\"cMyMixin\"), superclass: SymbolName(\"cMixin\"), mixins: [], members: [], metadata: [] }) })"
        );
        assert_eq!(format!("{:?}", class_hierarchy.next()), "None");
    }

    #[test]
    fn test_class_metadata_attributes() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            r#"
{ Description = "A test description" }
Class cMyBaseClass is a cBaseClass
End_Class

Class cMySubClass is a cMyBaseClass
End_Class
            "#,
            "test.pkg".into(),
            &index_ref,
        );
        let index = index_ref.get();

        let class = index
            .find_class(&"cMyBaseClass".into())
            .next()
            .and_then(|symbol_ref| index.resolve_symbol(symbol_ref))
            .unwrap();
        let mut tags = index.associated_meta_tags("Description".into(), class);
        assert_eq!(
            format!("{:?}", tags.next()),
            "Some(MetadataTag { name: SymbolName(\"Description\"), value: \"\\\"A test description\\\"\" })"
        );
        assert_eq!(format!("{:?}", tags.next()), "None");

        let class = index
            .find_class(&"cMySubClass".into())
            .next()
            .and_then(|symbol_ref| index.resolve_symbol(symbol_ref))
            .unwrap();
        let mut tags = index.associated_meta_tags("Description".into(), class);
        assert_eq!(
            format!("{:?}", tags.next()),
            "Some(MetadataTag { name: SymbolName(\"Description\"), value: \"\\\"A test description\\\"\" })"
        );
        assert_eq!(format!("{:?}", tags.next()), "None");
    }

    #[test]
    fn test_method_metadata_attributes() {
        let index_ref = IndexRef::make_test_index_ref();
        Indexer::index_test_content(
            r#"
Class cMyBaseClass is a cBaseClass
    { Description = "A test description for method" }
    Procedure TestMethod
    End_Procedure
End_Class

Class cMySubClass is a cMyBaseClass
    Procedure TestMethod
        Forward Send TestMethod
    End_Procedure
End_Class
            "#,
            "test.pkg".into(),
            &index_ref,
        );
        let index = index_ref.get();
        let mut methods = index
            .find_methods(&"TestMethod".into(), MethodKind::Msg)
            .filter_map(|symbol_ref| index.resolve_symbol(symbol_ref));

        let method = methods.next().unwrap();
        let mut tags = index.associated_meta_tags("Description".into(), method);
        assert_eq!(
            format!("{:?}", tags.next()),
            "Some(MetadataTag { name: SymbolName(\"Description\"), value: \"\\\"A test description for method\\\"\" })"
        );
        assert_eq!(format!("{:?}", tags.next()), "None");

        let method = methods.next().unwrap();
        let mut tags = index.associated_meta_tags("Description".into(), method);
        assert_eq!(
            format!("{:?}", tags.next()),
            "Some(MetadataTag { name: SymbolName(\"Description\"), value: \"\\\"A test description for method\\\"\" })"
        );
        assert_eq!(format!("{:?}", tags.next()), "None");
    }
}
