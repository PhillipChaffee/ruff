//! Information that spans the project: its models.

use ruff_db::files::File;
use ty_module_resolver::{Module, ResolverEnvironment, SearchPath, list_modules};
use ty_python_core::{Program, ProgramFile, global_scope, use_def_map};

use crate::types::{StaticClassLiteral, binding_type};
use crate::{Db, FxIndexSet, ProgramEnvironment};

use super::is_model;

/// The models that Django knows about when it uses a model defined in `file`: the models in the
/// global scope of `file` itself and of the project's `models` modules (see [`models_modules`]).
///
/// The models of `file` come first, followed by the models of the `models` modules in the order of
/// those modules, each model once.
pub(super) fn project_models<'db>(
    db: &'db dyn Db,
    file: ProgramFile<'db>,
) -> impl Iterator<Item = StaticClassLiteral<'db>> + 'db {
    file_models(db, file).chain(
        models_module_models(db, file.program(db))
            .iter()
            .copied()
            .filter(move |model| !file_models(db, file).any(|own| own == *model)),
    )
}

/// The models of the project's `models` modules, each model once. A module that several `models`
/// modules import from contributes its models only once.
#[salsa::tracked(returns(deref), cycle_initial=|_, _, _, _| Box::default(), heap_size=ruff_memory_usage::heap_size)]
fn models_module_models<'db>(
    db: &'db dyn Db,
    program: Program<'db>,
) -> Box<[StaticClassLiteral<'db>]> {
    let env = ProgramEnvironment::from_program(program);
    let models: FxIndexSet<_> = models_modules(db, env.resolver_environment(db))
        .iter()
        .flat_map(|module| file_models(db, ProgramFile::new(db, *module, program)))
        .collect();
    models.into_iter().collect()
}

/// The models in the global scope of `file`, including models that it imports, in the order of
/// their bindings.
fn file_models<'db>(
    db: &'db dyn Db,
    file: ProgramFile<'db>,
) -> impl Iterator<Item = StaticClassLiteral<'db>> + 'db {
    file_model_bindings(db, file)
        .iter()
        .map(|binding| binding.model)
}

/// A model that the global scope of a file binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct FileModelBinding<'db> {
    /// The position of the binding among the end-of-scope bindings of the global scope.
    position: usize,
    model: StaticClassLiteral<'db>,
}

/// The models of [`file_models`], each with the position of its first binding.
#[salsa::tracked(
    returns(deref),
    cycle_initial=|_, _, _, _| Box::default(),
    cycle_fn=file_model_bindings_cycle_fn,
    heap_size=ruff_memory_usage::heap_size
)]
fn file_model_bindings<'db>(
    db: &'db dyn Db,
    file: ProgramFile<'db>,
) -> Box<[FileModelBinding<'db>]> {
    let bindings = use_def_map(db, global_scope(db, file))
        .all_end_of_scope_symbol_bindings()
        .flat_map(|(_, bindings)| bindings.filter_map(|binding| binding.binding.definition()))
        .enumerate()
        .filter_map(|(position, definition)| {
            let model = binding_type(db, definition)
                .as_class_literal()?
                .as_static()?;
            is_model(db, model).then_some(FileModelBinding { position, model })
        });
    first_binding_of_each_model(bindings)
}

/// Keep the models of earlier iterations of a cycle.
///
/// A module-level call can depend on the models of its own module, through a reverse accessor:
/// ```py
/// Book.objects.get().review_set.all()
///
/// class Review(models.Model):
///     book = models.ForeignKey(Book, on_delete=models.CASCADE)
/// ```
/// Whether `class Review` is reachable depends on whether the call returns, so the type of
/// `class Review` is part of the cycle. While the cycle iterates, its type can be a provisional
/// value that is not a model, and `Review` would be left out and added back on alternate iterations.
/// Once the cycle has had a few iterations to settle, a model stays in the list, so the iteration
/// reaches a fixed point. The models stay in the order of their bindings, whichever iteration found
/// them.
fn file_model_bindings_cycle_fn<'db>(
    _db: &'db dyn Db,
    cycle: &salsa::Cycle,
    previous: &[FileModelBinding<'db>],
    current: Box<[FileModelBinding<'db>]>,
    _file: ProgramFile<'db>,
) -> Box<[FileModelBinding<'db>]> {
    if cycle.iteration() <= crate::TAINTED_CYCLES {
        return current;
    }
    let mut bindings: Vec<_> = previous.iter().chain(current.iter()).copied().collect();
    bindings.sort_by_key(|binding| binding.position);
    first_binding_of_each_model(bindings)
}

/// Keep the first of the bindings, ordered by position, of each model.
fn first_binding_of_each_model<'db>(
    bindings: impl IntoIterator<Item = FileModelBinding<'db>>,
) -> Box<[FileModelBinding<'db>]> {
    let mut models = FxIndexSet::default();
    bindings
        .into_iter()
        .filter(|binding| models.insert(binding.model))
        .collect()
}

/// The files of the project's `models` modules, including the submodules of a `models` package.
///
/// Django imports the `models` module of each installed app when it starts, and a model only
/// takes part in relations once its module is imported. We do not read the project's settings to
/// find the installed apps, so we treat every first-party module with a `models` component in its
/// name as the models of an app: `library.models` and `library.models.book`, for example.
#[salsa::tracked(returns(deref), heap_size=ruff_memory_usage::heap_size)]
pub(super) fn models_modules<'db>(
    db: &'db dyn Db,
    resolver_environment: ResolverEnvironment<'db>,
) -> Box<[File]> {
    let mut files = Vec::new();
    let mut pending: Vec<Module<'db>> = list_modules(db, resolver_environment)
        .iter()
        .copied()
        .filter(|module| {
            module
                .search_path(db)
                .is_some_and(SearchPath::is_first_party)
        })
        .collect();
    while let Some(module) = pending.pop() {
        if module
            .name(db)
            .components()
            .any(|component| component == "models")
            && let Some(file) = module.file(db)
        {
            files.push(file);
        }
        pending.extend(module.all_submodules(db));
    }
    files.sort_unstable();
    files.into_boxed_slice()
}
