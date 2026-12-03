//! Information that spans the project: its models, its settings, and the django-stubs aliases that
//! depend on them.

use ruff_db::files::File;
use ruff_db::parsed::parsed_module;
use ruff_python_ast::name::Name;
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{self as ast};
use rustc_hash::FxHashSet;
use ty_module_resolver::{
    ImportingFile, KnownModule, Module, ModuleName, ResolverEnvironment, SearchPath,
    file_to_module, list_modules, resolve_module_confident, resolve_module_for_import_from,
};
use ty_python_core::{Program, ProgramFile, global_scope, use_def_map};

use crate::place::{
    ConsideredDefinitions, DefinedPlace, Definedness, Place, global_symbol, known_module_symbol,
    symbol,
};
use crate::types::{
    KnownClass, Parameter, Parameters, Signature, StaticClassLiteral, Type, binding_type,
};
use crate::{Db, FxIndexSet, ProgramEnvironment};

use super::is_model;
use super::relations::registered_model;

/// Return the type of the setting `name` on `django.conf.settings`, an instance of `LazySettings`.
///
/// The stubs give every setting the type `Any`, through a `__getattr__` method. We look the setting
/// up in the project's settings module, if we can find it (see [`project_settings`]), and then in
/// `django.conf.global_settings`, where the stubs declare the defaults of Django's own settings
/// with their types, such as `DEBUG: bool`.
///
/// If we read the whole settings module, we also replace `__getattr__`, so that a setting that is
/// defined nowhere is reported. Otherwise, such a setting keeps the type `Any`.
pub(super) fn setting<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    name: &str,
) -> Option<Type<'db>> {
    // Settings are uppercase. Check the name first, because this runs for every class with an
    // unresolved attribute.
    let is_setting_name = name.starts_with(|c: char| c.is_ascii_uppercase())
        && !name.contains(|c: char| c.is_ascii_lowercase());
    if !(is_setting_name || name == "__getattr__")
        || !class.is_known(db, KnownClass::DjangoLazySettings)
    {
        return None;
    }
    let project_settings = project_settings(db, class.body_scope(db).program_file(db).program(db));

    if name == "__getattr__" {
        // Every setting that exists is a synthesized member, so `__getattr__` is only reached for
        // a name that is defined nowhere. Its parameter type `Never` rejects every name.
        let project_settings = project_settings?;
        if !project_settings.is_complete {
            return None;
        }
        let self_ty = Type::instance(db, env, class.default_specialization(db));
        let signature = Signature::new(
            Parameters::standard([
                Parameter::positional_or_keyword(Name::new_static("self"))
                    .with_annotated_type(self_ty),
                Parameter::positional_or_keyword(Name::new_static("name"))
                    .with_annotated_type(Type::Never),
            ]),
            Type::any(),
        );
        return Some(Type::function_like_callable(db, signature));
    }

    project_settings
        .and_then(|project_settings| {
            // A setting usually has a different value in each environment, as in `DEBUG = True`
            // for development, so we promote a literal value such as `True` to `bool`.
            global_symbol(db, project_settings.file, name)
                .place
                .ignore_possibly_undefined()
                .map(|ty| ty.promote(db, env))
        })
        .or_else(|| {
            known_module_symbol(db, env, KnownModule::DjangoConfGlobalSettings, name)
                .place
                .ignore_possibly_undefined()
        })
}

/// The settings module of the project, found without running any code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct ProjectSettings<'db> {
    file: ProgramFile<'db>,
    /// Whether we can see every setting that the module defines. A module that star-imports a
    /// module that we cannot resolve, for example, can define settings that we do not see.
    is_complete: bool,
}

/// Find the settings module of the project of `program`.
///
/// NOTE FOR REVIEWERS: this reads the project's own settings module, which no other part of ty's
/// Django support does. It runs no code. The settings give the types of `django.conf.settings`
/// (see [`setting`]) and the user model (see [`user_model_setting`]). Django reads the module
/// named by the `DJANGO_SETTINGS_MODULE` environment variable. We do not read the environment of
/// the process that runs ty, because it is usually not the environment that runs Django. Instead,
/// we use the default that a project's `manage.py` sets, as `django-admin startproject` generates
/// it:
/// ```py
/// os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
/// ```
///
/// We only use a first-party `manage` module. A project that sets `DJANGO_SETTINGS_MODULE`
/// elsewhere, or that runs with a different settings module than its `manage.py` names, can get
/// the wrong settings, which can report settings that the real settings module defines.
#[salsa::tracked(returns(copy), heap_size=ruff_memory_usage::heap_size)]
fn project_settings<'db>(db: &'db dyn Db, program: Program<'db>) -> Option<ProjectSettings<'db>> {
    let env = ProgramEnvironment::from_program(program);
    let resolver_environment = env.resolver_environment(db);
    let first_party_file = |name: &ModuleName| {
        let module = resolve_module_confident(db, resolver_environment, name)?;
        if !module
            .search_path(db)
            .is_some_and(SearchPath::is_first_party)
        {
            return None;
        }
        module.file(db)
    };

    let manage = first_party_file(&ModuleName::new_static("manage")?)?;
    let mut finder = SettingsModuleFinder::default();
    let program_file = |file| ProgramFile::new(db, file, program);
    finder.visit_body(
        parsed_module(db, program_file(manage).python_file(db))
            .load(db)
            .suite(),
    );
    let file = first_party_file(&ModuleName::new(&finder.settings_module?)?)?;

    // Follow the star imports of the settings module, which commonly splits its settings over
    // several modules with `from .base import *`.
    let mut visited = FxHashSet::default();
    let mut pending = vec![file];
    let mut is_complete = true;
    while let Some(file) = pending.pop() {
        if !visited.insert(file) {
            continue;
        }
        let mut checker = CompletenessChecker {
            db,
            importing_file: ImportingFile::File(file, resolver_environment),
            star_imports: Vec::new(),
            is_complete: true,
        };
        checker.visit_body(
            parsed_module(db, program_file(file).python_file(db))
                .load(db)
                .suite(),
        );
        is_complete &= checker.is_complete;
        pending.extend(checker.star_imports);
    }

    Some(ProjectSettings {
        file: program_file(file),
        is_complete,
    })
}

/// Finds the module name in `os.environ.setdefault("DJANGO_SETTINGS_MODULE", "<module>")`.
#[derive(Default)]
struct SettingsModuleFinder {
    settings_module: Option<String>,
}

impl<'ast> Visitor<'ast> for SettingsModuleFinder {
    fn visit_expr(&mut self, expr: &'ast ast::Expr) {
        if let ast::Expr::Call(call) = expr
            && let ast::Expr::Attribute(attribute) = &*call.func
            && attribute.attr.as_str() == "setdefault"
            && let [variable, value] = &*call.arguments.args
            && let Some(variable) = variable.as_string_literal_expr()
            && variable.value.to_str() == "DJANGO_SETTINGS_MODULE"
            && let Some(value) = value.as_string_literal_expr()
        {
            self.settings_module
                .get_or_insert_with(|| value.value.to_str().to_owned());
        }
        walk_expr(self, expr);
    }
}

/// Checks whether we can see every setting that a settings module defines, and collects the
/// modules that it star-imports.
///
/// A module can define names that we cannot see:
/// - through a star import that we cannot resolve, such as `from .local import *` for a file that
///   is not checked in;
/// - through `globals()`, `vars()`, `locals()`, `exec()`, `setattr()` or `sys.modules`, including
///   under another name, as in `g = globals`;
/// - through a module-level `__getattr__`;
/// - through `django-split-settings` (the `split_settings` package), which executes other files.
struct CompletenessChecker<'db> {
    db: &'db dyn Db,
    importing_file: ImportingFile<'db>,
    star_imports: Vec<File>,
    is_complete: bool,
}

impl<'ast> Visitor<'ast> for CompletenessChecker<'_> {
    fn visit_stmt(&mut self, stmt: &'ast ast::Stmt) {
        match stmt {
            ast::Stmt::ImportFrom(import)
                if import
                    .module
                    .as_ref()
                    .is_some_and(|module| is_split_settings(module.as_str())) =>
            {
                self.is_complete = false;
            }
            ast::Stmt::ImportFrom(import)
                if import.names.iter().any(|alias| &alias.name == "*") =>
            {
                match resolve_module_for_import_from(self.db, self.importing_file, import)
                    .and_then(|module| module.file(self.db))
                {
                    Some(file) => self.star_imports.push(file),
                    None => self.is_complete = false,
                }
            }
            ast::Stmt::Import(import)
                if import
                    .names
                    .iter()
                    .any(|alias| is_split_settings(alias.name.as_str())) =>
            {
                self.is_complete = false;
            }
            ast::Stmt::FunctionDef(function) if function.name.as_str() == "__getattr__" => {
                self.is_complete = false;
            }
            _ => {}
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'ast ast::Expr) {
        // Any mention counts, called or not, so that an alias such as `g = globals` and an
        // attribute such as `builtins.globals` or `sys.modules` are caught as well.
        let name = match expr {
            ast::Expr::Name(name) => Some(name.id.as_str()),
            ast::Expr::Attribute(attribute) => Some(attribute.attr.as_str()),
            _ => None,
        };
        if name.is_some_and(|name| {
            matches!(
                name,
                "globals" | "vars" | "locals" | "exec" | "setattr" | "modules"
            )
        }) {
            self.is_complete = false;
        }
        walk_expr(self, expr);
    }
}

/// Returns whether `module` is the `split_settings` package of `django-split-settings`, or one of
/// its submodules.
fn is_split_settings(module: &str) -> bool {
    module == "split_settings" || module.starts_with("split_settings.")
}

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

/// Return the instance type of the user model that the `AUTH_USER_MODEL` setting of the project
/// names (see [`user_model_setting`]), if we can determine it.
pub(super) fn user_model<'db>(db: &'db dyn Db, env: &ProgramEnvironment<'db>) -> Option<Type<'db>> {
    match user_model_setting(db, env.program(db))? {
        "auth.User" => known_module_symbol(db, env, KnownModule::DjangoContribAuthModels, "User")
            .place
            .ignore_possibly_undefined()?
            .to_instance_approximation(db, env),
        reference => registered_model(db, env, reference),
    }
}

/// Return the value of the `AUTH_USER_MODEL` setting of the project of `program`, which names the
/// user model as `"<app label>.<model>"`, if we can determine it without running any code.
///
/// The value must be a string literal that the settings module always assigns:
/// ```py
/// AUTH_USER_MODEL = "accounts.Member"
/// ```
///
/// Without such an assignment, the value is Django's default, `"auth.User"`. We only use the
/// settings module if we can see every setting that it defines (see [`project_settings`]), because
/// it could otherwise set `AUTH_USER_MODEL` in a way that we do not see.
///
/// We read the value that the setting has at the end of the settings module. If it is assigned only
/// under a condition, or assigned different strings in different branches, we do not know the
/// user model:
/// ```py
/// if DEBUG:
///     AUTH_USER_MODEL = "accounts.Member"
/// ```
///
/// A binding through a star import, as in `from .base import *`, is only always defined if the
/// imported module always defines the setting, so the same holds for a settings package.
fn user_model_setting<'db>(db: &'db dyn Db, program: Program<'db>) -> Option<&'db str> {
    let project_settings = project_settings(db, program)?;
    if !project_settings.is_complete {
        return None;
    }
    let scope = global_scope(db, project_settings.file);
    match symbol(
        db,
        scope,
        "AUTH_USER_MODEL",
        ConsideredDefinitions::EndOfScope,
    )
    .place
    {
        Place::Undefined => Some("auth.User"),
        Place::Defined(DefinedPlace {
            ty,
            definedness: Definedness::AlwaysDefined,
            ..
        }) => Some(ty.as_string_literal()?.value(db)),
        Place::Defined(_) => None,
    }
}

/// Return the type that one of django-stubs' type aliases denotes, if we replace it.
///
/// `_User` in `django.contrib.auth.models` is the stubs' placeholder for the model named by the
/// `AUTH_USER_MODEL` setting. It is declared as `AbstractBaseUser` and used wherever Django
/// returns the user model, such as `get_user_model()` and `HttpRequest.user`. The stubs expect a
/// type checker to refine it. We use the model that the project's settings name (see
/// [`user_model_setting`]). When we cannot determine that model, we use `AbstractUser`: it is the
/// base class of Django's default `User` model and of most custom user models, and it has the
/// attributes that `AbstractBaseUser` lacks, such as `username` and `is_superuser`.
pub(in crate::types) fn type_alias_override<'db>(
    db: &'db dyn Db,
    file: ProgramFile<'db>,
    name: &str,
) -> Option<Type<'db>> {
    // Check the name first to avoid a module-resolution query for every type alias.
    let module = match name {
        "_User" => KnownModule::DjangoContribAuthModels,
        _ => return None,
    };
    if !file_to_module(db, file.resolver_file(db))
        .is_some_and(|file_module| file_module.is_known(db, module))
    {
        return None;
    }

    let env = ProgramEnvironment::from_file(file);
    let instance_of = |module, class| {
        known_module_symbol(db, &env, module, class)
            .place
            .ignore_possibly_undefined()?
            .to_instance_approximation(db, &env)
    };
    user_model(db, &env).or_else(|| instance_of(module, "AbstractUser"))
}
