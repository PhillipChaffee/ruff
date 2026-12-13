//! The project's settings module, which we read as source without running it.

use ruff_db::files::File;
use ruff_db::parsed::parsed_module;
use ruff_python_ast as ast;
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use rustc_hash::FxHashSet;
use ty_module_resolver::{
    ImportingFile, ModuleName, SearchPath, resolve_module_confident, resolve_module_for_import_from,
};
use ty_python_core::{Program, ProgramFile};

use crate::Db;

/// The settings module of the project, found without running any code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
pub(super) struct ProjectSettings<'db> {
    pub(super) file: ProgramFile<'db>,
    /// Whether we can see every setting that the module defines. A module that star-imports a
    /// module that we cannot resolve, for example, can define settings that we do not see.
    pub(super) is_complete: bool,
}

/// Finds the settings module of the project of `program`.
///
/// This reads the project's own settings module, which no other part of ty's Django support does.
/// It runs no code. The settings give the user model (see
/// [`user_model_class`](super::user_model::user_model_class)). Django reads the module named by the
/// `DJANGO_SETTINGS_MODULE` environment variable. We do not read the environment of the process
/// that runs ty, because it is usually not the environment that runs Django. Instead, we use the
/// default that a project's `manage.py` sets, as `django-admin startproject` generates it:
/// ```py
/// os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
/// ```
///
/// We only use a first-party `manage` module and a first-party settings module. A project that
/// sets `DJANGO_SETTINGS_MODULE` elsewhere has no settings module that we can find. A project that
/// runs with a different settings module than its `manage.py` names gets the settings of the module
/// that `manage.py` names.
#[salsa::tracked(returns(copy), heap_size=ruff_memory_usage::heap_size)]
pub(super) fn project_settings<'db>(
    db: &'db dyn Db,
    program: Program<'db>,
) -> Option<ProjectSettings<'db>> {
    let resolver_environment = program.resolver_environment(db);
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
    finder.visit_body(
        parsed_module(db, program.program_file(db, manage).python_file(db))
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
            parsed_module(db, program.program_file(db, file).python_file(db))
                .load(db)
                .suite(),
        );
        is_complete &= checker.is_complete;
        pending.extend(checker.star_imports);
    }

    Some(ProjectSettings {
        file: program.program_file(db, file),
        is_complete,
    })
}

/// Finds the module name in a call `<object>.setdefault("DJANGO_SETTINGS_MODULE", "<module>")`.
///
/// `manage.py` calls it on `os.environ`. We do not check the object, so that a call on `environ`
/// after `from os import environ` is found as well.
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
///   under another name, as in `g = globals` or `from builtins import globals as namespace`;
/// - through a module-level `__getattr__`. We also count a method of that name, which is rare in a
///   settings module;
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
            // An import can give one of these names a name that `visit_expr` does not know, as
            // in `from builtins import globals as namespace`.
            ast::Stmt::ImportFrom(import)
                if import
                    .names
                    .iter()
                    .any(|alias| can_define_names(alias.name.as_str())) =>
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
        if name.is_some_and(can_define_names) {
            self.is_complete = false;
        }
        walk_expr(self, expr);
    }
}

/// Returns whether `name` is one through which a module can define names that we do not see:
/// `globals`, `vars`, `locals`, `exec`, `setattr`, or `modules` of `sys`.
fn can_define_names(name: &str) -> bool {
    matches!(
        name,
        "globals" | "vars" | "locals" | "exec" | "setattr" | "modules"
    )
}

/// Returns whether `module` is the `split_settings` package of `django-split-settings`, or one of
/// its submodules.
fn is_split_settings(module: &str) -> bool {
    module == "split_settings" || module.starts_with("split_settings.")
}
