//! Where a class or a file comes from: one of Django's own modules, a known module, or the project.

use ty_module_resolver::{KnownModule, SearchPath, file_to_module};
use ty_python_core::ProgramFile;

use crate::place::known_module_symbol;
use crate::types::StaticClassLiteral;
use crate::{Db, ProgramEnvironment};

/// Returns whether `class` is defined in a module of the `django` package.
///
/// Django support treats a project's subclass of a Django class differently from Django's own
/// classes. django-stubs declares the types of Django's own classes, so those are used as they are.
/// A project's subclass can change what Django does with it, for example by overriding a field's
/// conversion methods, so it is inspected for such changes.
pub(super) fn is_defined_in_django<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> bool {
    file_to_module(db, class.program_file(db).resolver_file(db))
        .is_some_and(|module| module.name(db).first_component() == "django")
}

/// Returns whether `file` is the module `module`.
pub(super) fn is_module(db: &dyn Db, file: ProgramFile<'_>, module: KnownModule) -> bool {
    file_to_module(db, file.resolver_file(db)).is_some_and(|found| found.is_known(db, module))
}

/// Returns whether `file` belongs to the project, rather than to an installed package.
pub(super) fn is_first_party(db: &dyn Db, file: ProgramFile<'_>) -> bool {
    file_to_module(db, file.resolver_file(db))
        .and_then(|module| module.search_path(db))
        .is_some_and(SearchPath::is_first_party)
}

/// Returns the class `name` that the known module `module` defines, or `None` if the module does
/// not resolve or `name` is not a class in it.
pub(super) fn known_module_class<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    module: KnownModule,
    name: &str,
) -> Option<StaticClassLiteral<'db>> {
    known_module_symbol(db, env, module, name)
        .place
        .ignore_possibly_undefined()?
        .as_class_literal()?
        .as_static()
}
