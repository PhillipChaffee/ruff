mod constructor;
mod definitions;
mod exceptions;
mod field_values;
mod inheritance;
mod integrations;
mod lookups;
mod managers;
mod many_to_many;
mod narrowing;
mod queryset;
mod relation_targets;
mod settings;
mod user_model;

use ruff_db::parsed::parsed_module;
use ruff_python_ast::name::Name;
use ruff_python_stdlib::identifiers::is_identifier;
use rustc_hash::FxHashSet;
use ty_module_resolver::KnownModule;
use ty_python_core::{
    definition::{Definition, DefinitionKind},
    place_table, semantic_index, use_def_map,
};

use crate::place::{known_module_symbol, place_from_bindings};
use crate::types::attribute_write::{DescriptorSetterDomain, descriptor_setter_domain};
use crate::types::infer::nearest_enclosing_class;
use crate::types::member::class_member;
use crate::types::{
    BindingContext, BoundTypeVarInstance, ClassBase, ClassType, GenericContext, KnownClass,
    MemberLookupPolicy, Parameter, Parameters, PropertyInstanceType, SelfTypeVarOrigin, Signature,
    Specialization, StaticClassLiteral, Type, UnionType, binding_type, definition_expression_type,
};
use crate::{Db, ProgramEnvironment};

use self::constructor::init_method;
use self::definitions::is_defined_in_django;
use self::exceptions::model_exception;
use self::field_values::relation_field_type;
use self::field_values::renamed_field;
pub(in crate::types) use self::field_values::{RefinedMember, refined_class_member};
use self::inheritance::parent_link_member;
pub(in crate::types) use self::integrations::{get_model_return_type, is_drf_serializer};
pub(in crate::types) use self::managers::{from_queryset_return_type, is_copied_member};
use self::managers::{inherited_manager, manager_queryset_method};
pub(in crate::types) use self::narrowing::is_nullable_foreign_key_id;
pub(in crate::types) use self::queryset::{
    constructed_instance_type, method_return_type, report_queryset_call, type_alias_value_override,
};
use self::relation_targets::Relation;
pub(in crate::types) use self::user_model::type_alias_override;

/// Returns whether `class` is a subclass of Django's `ModelForm`.
pub(in crate::types) fn is_model_form<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> bool {
    class
        .iter_mro(db, None)
        .skip(1)
        .filter_map(ClassBase::into_class)
        .any(|base| base.is_known(db, KnownClass::DjangoModelForm))
}

/// The type of a Django model field, and metadata extracted from the field construction.
///
/// For example, `isbn` is a `CharField` with `metadata.primary_key` set to `true`.
/// ```py
/// class Book(models.Model):
///     isbn = CharField(max_length=13, primary_key=True)
/// ```
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct Field<'db> {
    name: Name,
    /// The name that the field is assigned to in the class body. It differs from `name` when the
    /// `name` argument renames the field.
    symbol: Name,
    ty: Type<'db>,
    /// The relation that the field creates, if it is a relation field.
    relation: Option<Box<Relation<'db>>>,
    metadata: FieldMetadata,
}

impl<'db> Field<'db> {
    /// Non-nullable `DateField` subclasses, including `DateTimeField`, support date navigation.
    fn has_date_navigation_methods(&self, db: &'db dyn Db, env: &ProgramEnvironment<'db>) -> bool {
        !self.metadata.null && is_field_type(db, env, self.ty, KnownClass::DjangoDateField)
    }

    /// Create a field by extracting the metadata from its definition.
    fn from_definition(
        db: &'db dyn Db,
        name: Name,
        ty: Type<'db>,
        definition: Definition<'db>,
    ) -> Self {
        let mut field = Field {
            symbol: name.clone(),
            name,
            ty,
            relation: None,
            metadata: FieldMetadata::default(),
        };
        let module = parsed_module(db, definition.python_file(db)).load(db);
        let kind = definition.kind(db);
        let value = match &kind {
            DefinitionKind::Assignment(assignment) => assignment.value(&module),
            DefinitionKind::AnnotatedAssignment(assignment) => {
                let Some(value) = assignment.value(&module) else {
                    return field;
                };
                value
            }
            _ => return field,
        };
        let Some(call) = value.as_call_expr() else {
            return field;
        };

        if let Some(name) = call.arguments.find_keyword("name")
            && let Some(name) =
                definition_expression_type(db, definition, &name.value).as_string_literal()
            && !name.value(db).is_empty()
        {
            field.name = Name::new(name.value(db));
        }

        field.relation = Relation::from_call(db, definition, call).map(Box::new);
        field.metadata.primary_key =
            call.arguments
                .find_keyword("primary_key")
                .is_some_and(|primary_key| {
                    definition_expression_type(db, definition, &primary_key.value)
                        == Type::bool_literal(true)
                });
        field.metadata.has_choices =
            call.arguments
                .find_keyword("choices")
                .is_some_and(|choices| {
                    !definition_expression_type(db, definition, &choices.value).is_none(db)
                });
        field.metadata.null = call.arguments.find_keyword("null").is_some_and(|null| {
            definition_expression_type(db, definition, &null.value).as_bool_literal() == Some(true)
        });
        field.metadata.to_field = call
            .arguments
            .find_keyword("to_field")
            .and_then(|to_field| {
                definition_expression_type(db, definition, &to_field.value)
                    .as_string_literal()
                    .map(|name| Name::new(name.value(db)))
            });
        field.metadata.parent_link =
            call.arguments
                .find_keyword("parent_link")
                .is_some_and(|parent_link| {
                    definition_expression_type(db, definition, &parent_link.value)
                        == Type::bool_literal(true)
                });
        field
    }
}

/// Metadata extracted from a Django field's construction.
#[derive(Debug, Clone, Default, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
#[expect(clippy::struct_excessive_bools)]
struct FieldMetadata {
    primary_key: bool,
    has_choices: bool,
    null: bool,
    to_field: Option<Name>,
    /// Whether the field is declared with `parent_link=True`. Such a `OneToOneField` links the
    /// model to a parent in multi-table inheritance, instead of the link that Django would add
    /// (see [`inheritance::parent_link_member`]).
    parent_link: bool,
}

/// All fields defined on this Django model (not including base class fields).
#[salsa::tracked(returns(deref), heap_size=ruff_memory_usage::heap_size)]
fn own_model_fields<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> Box<[Field<'db>]> {
    let env = ProgramEnvironment::from_scope(class.body_scope(db));
    let table = place_table(db, class.body_scope(db));
    use_def_map(db, class.body_scope(db))
        .all_end_of_scope_symbol_bindings()
        .flat_map(|(symbol_id, bindings)| {
            let name = table.symbol(symbol_id).name();
            bindings.filter_map(move |binding| {
                binding
                    .binding
                    .definition()
                    .map(|definition| (name, definition))
            })
        })
        .filter_map(|(name, definition)| {
            let field_ty = binding_type(db, definition);
            let is_field = field_ty.nominal_class(db, &env).is_some_and(|class| {
                class
                    .iter_mro(db)
                    .filter_map(ClassBase::into_class)
                    .any(|base| base.is_known(db, KnownClass::DjangoField))
            });
            if !is_field {
                return None;
            }
            Some(Field::from_definition(
                db,
                name.clone(),
                field_ty,
                definition,
            ))
        })
        .collect()
}

/// A field that Django copies into a model from an abstract base of the model.
#[derive(Debug, Clone, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct CopiedField<'db> {
    name: Name,
    /// The abstract model whose class body declares the field.
    declared_in: StaticClassLiteral<'db>,
    /// The position of the field in `own_model_fields` of `declared_in`.
    index: usize,
}

/// Returns the fields that Django copies into the model `class` from its abstract bases, in the
/// order in which Django copies them.
///
/// This follows `ModelBase.__new__` in `django/db/models/base.py`. Django walks the MRO of `class`
/// and copies the fields of each abstract model that `class` lists as a base, including the fields
/// that the abstract model copied from its own abstract bases. It does not copy a field if an
/// attribute of the same name already exists when it gets to the abstract model: an attribute of
/// `class`, a field that it copied from an earlier abstract model, a field of a concrete model that
/// `class` lists as a base, or an attribute of a class before the abstract model in the MRO that
/// `class` does not list as a model base.
///
/// As a result, a model that inherits from an abstract model only through a concrete model, such
/// as a proxy model or a child in multi-table inheritance, has no copy of its own. It shares the
/// copy of the concrete model:
/// ```py
/// class Node(models.Model):
///     parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)
///
///     class Meta:
///         abstract = True
///
/// class Category(Node):  # Django copies `parent` into `Category`.
///     pass
///
/// class Subcategory(Category):  # `Subcategory().parent` is the field of `Category`.
///     pass
/// ```
#[salsa::tracked(
    returns(deref),
    cycle_initial=|_, _, _, _| Box::default(),
    heap_size=ruff_memory_usage::heap_size,
)]
fn abstract_base_fields<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> Box<[CopiedField<'db>]> {
    let model_bases: Vec<_> = class
        .explicit_bases(db)
        .iter()
        .filter_map(|base| base.to_class_type(db)?.static_class_literal(db))
        .filter(|base| base.is_django_model(db))
        .collect();
    // Every abstract model is a subclass of `Model`, so it comes before `Model` in the MRO.
    let bases = class
        .iter_mro(db, None)
        .filter_map(ClassBase::into_class)
        .take_while(|base| !base.is_known(db, KnownClass::DjangoModel))
        .filter_map(|base| base.static_class_literal(db));

    let mut existing = FxHashSet::default();
    let mut copied = Vec::new();
    for base in bases {
        if model_bases.contains(&base) {
            let fields = own_model_fields(db, base)
                .iter()
                .enumerate()
                .map(|(index, field)| CopiedField {
                    name: field.name.clone(),
                    declared_in: base,
                    index,
                })
                .chain(abstract_base_fields(db, base).iter().cloned());
            if model_metadata(db, base).is_abstract {
                copied.extend(fields.filter(|field| existing.insert(field.name.clone())));
            } else {
                existing.extend(fields.map(|field| field.name));
            }
            continue;
        }

        // Any other class, including `class` itself, which comes first in the MRO, already has
        // its attributes when Django gets to the abstract models after it.
        let table = place_table(db, base.body_scope(db));
        existing.extend(
            table
                .symbols()
                .filter(|symbol| symbol.is_bound())
                .map(|symbol| symbol.name().clone()),
        );
        // A model also has attributes for its renamed fields and the fields it copies, which its
        // class body does not bind.
        if base.is_django_model(db) {
            existing.extend(
                own_model_fields(db, base)
                    .iter()
                    .map(|field| field.name.clone()),
            );
            if base != class {
                existing.extend(
                    abstract_base_fields(db, base)
                        .iter()
                        .map(|field| field.name.clone()),
                );
            }
        }
    }
    copied.into_boxed_slice()
}

/// Finds the field named `name` that Django copies into the model `class` from an abstract base
/// (see [`abstract_base_fields`]). Returns the field and its type, specialized for `class` with
/// `specialization`.
fn abstract_base_field<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
) -> Option<(&'db Field<'db>, Type<'db>)> {
    let copied = abstract_base_fields(db, class)
        .iter()
        .find(|field| field.name == name)?;
    let field = own_model_fields(db, copied.declared_in).get(copied.index)?;
    let declared_in = class
        .iter_mro(db, specialization)
        .filter_map(ClassBase::into_class)
        .find(|base| base.static_class_literal(db) == Some(copied.declared_in))?;
    Some((field, declared_in.specialize_type(db, field.ty)))
}

/// Returns the first class in the MRO of `class`, specialized with `specialization`, that has the
/// field `field` of the class body of `declared_in`: `declared_in` itself, or a model that copies
/// the field from it (see [`abstract_base_fields`]).
fn field_owner<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    declared_in: StaticClassLiteral<'db>,
    field: &Field<'db>,
) -> Option<ClassType<'db>> {
    class
        .iter_mro(db, specialization)
        .filter_map(ClassBase::into_class)
        .find(|base| {
            base.static_class_literal(db).is_some_and(|base| {
                base == declared_in
                    || (base.is_django_model(db)
                        && abstract_base_fields(db, base).iter().any(|copied| {
                            copied.declared_in == declared_in && copied.name == field.name
                        }))
            })
        })
}

/// Metadata extracted from a Django model's `Meta` configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, get_size2::GetSize, salsa::SalsaValue)]
struct ModelMetadata {
    is_abstract: bool,
    /// Whether the model is a proxy model, which shares the database table of its concrete model
    /// (see [`relation_targets::concrete_model`]).
    is_proxy: bool,
}

#[salsa::tracked(returns(copy), heap_size=ruff_memory_usage::heap_size)]
fn model_metadata<'db>(db: &'db dyn Db, class: StaticClassLiteral<'db>) -> ModelMetadata {
    let env = ProgramEnvironment::from_scope(class.body_scope(db));
    // Only this model's own `Meta` decides. Django removes `Meta` from every model that is not
    // abstract, so a model without a `Meta` of its own can only inherit the `Meta` of an abstract
    // model, whose `abstract` Django resets (see `is_abstract`). We assume that such a `Meta` does
    // not set `proxy`.
    let Some(meta) = own_meta(db, class) else {
        return ModelMetadata::default();
    };
    ModelMetadata {
        is_abstract: is_abstract(db, &env, class, meta),
        // Django reads `proxy` from the `Meta` class and its bases. Unlike `abstract` (see
        // `is_abstract`), it never resets the option, so every base of the `Meta` class counts.
        is_proxy: meta
            .iter_mro(db, None)
            .filter_map(ClassBase::into_class)
            .map_while(|meta_base| meta_base.static_class_literal(db))
            .find_map(|meta_base| meta_setting(db, &env, meta_base, "proxy"))
            .unwrap_or(false),
    }
}

/// Returns whether `meta`, the `Meta` class of the model `class`, makes the model abstract.
fn is_abstract<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    meta: StaticClassLiteral<'db>,
) -> bool {
    // django-stubs gives a `Meta` class only to Django's own abstract models, such as
    // `AbstractUser`, and declares its `abstract` option without a value.
    if is_defined_in_django(db, class) {
        return true;
    }
    for meta_base in meta.iter_mro(db, None).filter_map(ClassBase::into_class) {
        let Some(meta_base) = meta_base.static_class_literal(db) else {
            return false;
        };
        // Django resets an abstract model's Meta.abstract to False during model creation.
        // A child can inherit other options from that Meta, but must set abstract=True itself.
        let enclosing_scope = meta_base.definition(db).scope(db);
        if let Some(owner) = nearest_enclosing_class(
            db,
            semantic_index(db, enclosing_scope.program_file(db)),
            enclosing_scope,
        ) && owner != class
            && owner.is_django_model(db)
            && own_meta(db, owner) == Some(meta_base)
        {
            return false;
        }

        if let Some(is_abstract) = meta_setting(db, env, meta_base, "abstract") {
            return is_abstract;
        }
    }
    false
}

/// Returns whether the body of the `Meta` class `meta` sets the option `name` to `True`, or `None`
/// if its body does not set `name`.
fn meta_setting<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    meta: StaticClassLiteral<'db>,
    name: &str,
) -> Option<bool> {
    class_body_value(db, env, meta, name).map(|value| value == Type::bool_literal(true))
}

/// Returns the type of the value that the body of the class `class` assigns to `name`, such as an
/// option of a `Meta` class, or `None` if the body does not assign `name`.
///
/// This is the type of the assigned value itself, not the public type of the attribute, so a
/// literal keeps its literal type: `proxy = True` gives `Literal[True]`, not `bool`.
fn class_body_value<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    name: &str,
) -> Option<Type<'db>> {
    let scope = class.body_scope(db);
    let symbol = place_table(db, scope).symbol_id(name)?;
    place_from_bindings(
        db,
        env,
        use_def_map(db, scope).end_of_scope_symbol_bindings(symbol),
    )
    .place
    .ignore_possibly_undefined()
}

fn own_meta<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> Option<StaticClassLiteral<'db>> {
    let meta = class_member(db, class.body_scope(db), "Meta")
        .ignore_possibly_undefined()?
        .as_class_literal()?
        .as_static()?;
    (meta.name(db).as_str() == "Meta" && meta.definition(db).scope(db) == class.body_scope(db))
        .then_some(meta)
}

/// List the names that Django generates for a model.
pub(in crate::types) fn synthesized_member_names<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    receiver: Type<'db>,
) -> Vec<Name> {
    let Some(class) = (match receiver {
        Type::NominalInstance(instance) => Some(instance.class(db, env)),
        Type::SubclassOf(subclass) => subclass.subclass_of().into_class(db, env),
        _ => receiver.to_class_type(db),
    }) else {
        return Vec::new();
    };

    let mut names = vec![Name::new_static("id"), Name::new_static("pk")];
    for base in class
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .take_while(|base| !base.is_known(db, KnownClass::DjangoModel))
    {
        let Some(literal) = base.static_class_literal(db) else {
            continue;
        };
        for field in own_model_fields(db, literal) {
            let name = field.name.as_str();
            if field.metadata.has_choices {
                names.push(Name::concat(&["get_", name, "_display"]));
            }
            if field.has_date_navigation_methods(db, env) {
                names.push(Name::concat(&["get_next_by_", name]));
                names.push(Name::concat(&["get_previous_by_", name]));
            }
            let field_ty = base.specialize_type(db, field.ty);
            if is_field_type(db, env, field_ty, KnownClass::DjangoForeignKey) {
                names.push(Name::concat(&[name, "_id"]));
            }
        }
    }

    names.retain(|name| {
        if !is_identifier(name) {
            return false;
        }

        !class
            .class_member(db, env, name, MemberLookupPolicy::REQUIRE_CONCRETE)
            .place
            .is_undefined()
    });
    names
}

fn is_field_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    ty: Type<'db>,
    kind: KnownClass,
) -> bool {
    let Some(field_class) = kind.try_to_class_literal(db, env) else {
        return false;
    };
    ty.nominal_class(db, env)
        .is_some_and(|class| class.is_subtype_of_class_literal(db, field_class.into()))
}

/// Provides synthesized attributes and methods for Django models, and the methods that a manager
/// copies from its `QuerySet` class.
pub(in crate::types) fn synthesized_member<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
) -> Option<Type<'db>> {
    // A manager has the methods that it copies from its `QuerySet` class, which no class body of
    // the manager declares, so the member lookup reaches `BaseManager` for them.
    if class.is_known(db, KnownClass::DjangoBaseManager) {
        return manager_queryset_method(db, env, specialization?, name);
    }
    if (name.starts_with("__") && name != "__init__") || !class.is_django_model(db) {
        return None;
    }
    if name == "__init__" {
        return init_method(db, env, class, specialization);
    }
    if matches!(
        name,
        "DoesNotExist" | "MultipleObjectsReturned" | "NotUpdated"
    ) {
        return model_exception(db, env, class, name);
    }
    let model = || class.apply_optional_specialization(db, specialization);
    if matches!(name, "id" | "pk") {
        let field = primary_key_field(db, env, class, specialization, name)?;
        return if name == "pk" {
            primary_key_property(db, env, Type::instance(db, env, model()), field)
        } else {
            Some(field)
        };
    }

    let find_field = |name: &str| {
        own_model_fields(db, class)
            .iter()
            .find(|field| field.name == name)
    };
    if let Some(field) = name
        .strip_circumfix("get_", "_display")
        .and_then(find_field)
        && field.metadata.has_choices
    {
        return Some(display_method(db, env, model()));
    }
    if let Some(field) = name
        .strip_prefix("get_next_by_")
        .or_else(|| name.strip_prefix("get_previous_by_"))
        .and_then(find_field)
        && field.has_date_navigation_methods(db, env)
    {
        return Some(date_navigation_method(db, env, model()));
    }
    if let Some(field) = renamed_field(db, class, specialization, name) {
        return Some(field);
    }
    // Django binds a manager that a base class declares to this model.
    if let Some(manager) = inherited_manager(db, class, name) {
        return Some(manager);
    }
    // A field that Django copies from an abstract base is not in the model's class body, so the
    // member lookup asks for it here before it finds the field on the abstract base. Django
    // resolves the target of the copy for this model:
    // ```py
    // class Node(models.Model):
    //     parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)
    //
    //     class Meta:
    //         abstract = True
    //
    // class Category(Node):
    //     pass
    //
    // # Category().parent has type Category | None.
    // ```
    // A field of this model's own class body is never a copy, because Django does not copy a
    // field over an attribute that the model already has (see `abstract_base_fields`).
    // `refined_class_member` resolves its target.
    if let Some((field, field_ty)) = abstract_base_field(db, class, specialization, name)
        && let Some(field) = relation_field_type(db, env, model(), field, field_ty)
    {
        return Some(field);
    }
    // The link to a concrete parent in multi-table inheritance. `<parent>_ptr_id` belongs to this
    // link, not to a field of the class body, so it is looked up before `<field>_id`.
    if let Some(link) = parent_link_member(db, env, class, specialization, name) {
        // An explicit declaration of the link or of its ID, in the model or in one of its
        // bases, takes precedence over the automatic link.
        return (!has_explicit_member(db, class, specialization, name)).then_some(link);
    }
    // Like the field itself, the `<field>_id` attribute of a copied field belongs to this model,
    // which its target is resolved for.
    if let Some(field_name) = name.strip_suffix("_id")
        && let Some((field, field_ty)) = abstract_base_field(db, class, specialization, field_name)
    {
        // An explicit declaration of the ID, in the model or in one of its bases, takes
        // precedence, as it does over the ID of a field of the model's own class body:
        //
        // ```py
        // class Rented(models.Model):
        //     tenant = models.ForeignKey("Place", on_delete=models.CASCADE)
        //     class Meta:
        //         abstract = True
        //
        // class StallAnnotations:
        //     tenant_id: int
        //
        // class Stall(StallAnnotations, Rented): ...
        //
        // # Stall().tenant_id has the declared type `int`.
        // ```
        if has_explicit_member(db, class, specialization, name) {
            return None;
        }
        let field_ty = relation_field_type(db, env, model(), field, field_ty).unwrap_or(field_ty);
        return foreign_key_id_type(db, env, model(), field_ty, &field.metadata);
    }

    let field = find_field(name.strip_suffix("_id")?)?;
    if has_explicit_member(db, class, specialization, name) {
        return None;
    }
    let field_ty = field.ty.apply_optional_specialization(db, specialization);
    let field_ty = relation_field_type(db, env, model(), field, field_ty).unwrap_or(field_ty);
    foreign_key_id_type(db, env, model(), field_ty, &field.metadata)
}

/// Django exposes `Model.pk` as a writable property. Its getter and setter delegate to the
/// primary key field, which may accept more types than it returns.
fn primary_key_property<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    instance: Type<'db>,
    field: Type<'db>,
) -> Option<Type<'db>> {
    let read_ty =
        field.class_variable_read_type(db, env, Some(instance), instance.to_meta_type(db, env))?;
    let write_ty = field_write_type(db, env, instance, field, read_ty);
    Some(writable_property(db, env, instance, read_ty, write_ty))
}

fn field_write_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    instance: Type<'db>,
    field: Type<'db>,
    read_ty: Type<'db>,
) -> Type<'db> {
    match descriptor_setter_domain(db, env, field, instance) {
        DescriptorSetterDomain::Known(ty) => ty,
        DescriptorSetterDomain::Missing => read_ty,
        DescriptorSetterDomain::Deferred => Type::unknown(),
    }
}

fn writable_property<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    instance: Type<'db>,
    read_ty: Type<'db>,
    write_ty: Type<'db>,
) -> Type<'db> {
    let receiver =
        Parameter::positional_only(Some(Name::new_static("self"))).with_annotated_type(instance);
    let getter = Type::single_callable(
        db,
        Signature::new(Parameters::standard([receiver.clone()]), read_ty),
    );
    let setter = Type::single_callable(
        db,
        Signature::new(
            Parameters::standard([
                receiver,
                Parameter::positional_only(Some(Name::new_static("value")))
                    .with_annotated_type(write_ty),
            ]),
            Type::none(db, env),
        ),
    );
    Type::PropertyInstance(PropertyInstanceType::new(
        db,
        Some(getter),
        Some(setter),
        None,
    ))
}

/// Explicit declarations take precedence over synthesized primary and foreign key attributes.
fn has_explicit_member<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
) -> bool {
    class
        .iter_mro(db, specialization)
        .filter_map(ClassBase::into_class)
        .filter_map(|base| base.static_class_literal(db))
        .filter(|base| !base.is_known(db, KnownClass::DjangoModel))
        .any(|base| !class_member(db, base.body_scope(db), name).is_undefined())
}

/// Find the field backing a synthesized `id` or `pk` attribute.
///
/// Without an explicit primary key, both `id` and `pk` have type `int`:
/// ```py
/// class Book(models.Model):
///     title = models.CharField(max_length=200)
///
/// # Book().id and Book().pk have type int.
/// ```
///
/// With an explicit primary key, `pk` has that field's value type and no automatic `id` is added:
/// ```py
/// class Book(models.Model):
///     isbn = models.CharField(max_length=13, primary_key=True)
///
/// # Book().id does not exist; Book().pk has type str.
/// ```
fn primary_key_field<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: StaticClassLiteral<'db>,
    specialization: Option<Specialization<'db>>,
    name: &str,
) -> Option<Type<'db>> {
    if has_explicit_member(db, class, specialization, name) {
        return None;
    }

    for base in class
        .iter_mro(db, specialization)
        .filter_map(ClassBase::into_class)
        .take_while(|base| !base.is_known(db, KnownClass::DjangoModel))
    {
        if let Some(literal) = base.static_class_literal(db)
            && let Some(field) = own_primary_key(db, literal)
        {
            return (name == "pk").then(|| {
                let field_ty = base.specialize_type(db, field.ty);
                let model = class.apply_optional_specialization(db, specialization);
                // The target is resolved for the model that has the field: the model that declares
                // it, or the first one that copies it from an abstract base. A proxy model or a
                // child in multi-table inheritance shares the field of its concrete base.
                let owner = field_owner(db, class, specialization, literal, field).unwrap_or(base);
                let field_ty =
                    relation_field_type(db, env, owner, field, field_ty).unwrap_or(field_ty);
                foreign_key_id_type(db, env, model, field_ty, &field.metadata).unwrap_or(field_ty)
            });
        }
    }

    // Abstract models do not have an automatic primary key. django-stubs uses Django's own abstract
    // models in place of the concrete model of a project, such as `AbstractBaseUser` for the type
    // of `request.user`, so these keep the automatic primary key of that model.
    if model_metadata(db, class).is_abstract && !is_defined_in_django(db, class) {
        return None;
    }

    known_module_symbol(db, env, KnownModule::DjangoDbModelsFields, "AutoField")
        .place
        .ignore_possibly_undefined()?
        .to_instance_approximation(db, env)
}

/// Find a field constructed with `primary_key=True` in this class body.
fn own_primary_key<'db>(
    db: &'db dyn Db,
    class: StaticClassLiteral<'db>,
) -> Option<&'db Field<'db>> {
    own_model_fields(db, class)
        .iter()
        .find(|field| field.metadata.primary_key)
}

/// Model a relation's stored ID as a writable property for both `<field>_id` and `pk`.
///
/// Django installs a `ForeignKeyDeferredAttribute` for `<field>_id`. Its stub accepts and
/// returns `Any`, so we use a property to express the target field's distinct read and write types.
///
/// For example, `Book().author_id` has type `int`, matching `Author`'s automatic primary key:
/// ```py
/// class Author(models.Model):
///     pass
///
/// class Book(models.Model):
///     author = models.ForeignKey(Author, on_delete=models.CASCADE)
/// ```
fn foreign_key_id_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: ClassType<'db>,
    field_ty: Type<'db>,
    metadata: &FieldMetadata,
) -> Option<Type<'db>> {
    if !is_field_type(db, env, field_ty, KnownClass::DjangoForeignKey) {
        return None;
    }

    // Read the descriptor on an instance to recover the concrete related model.
    // Look up the target on the non-None part and preserve nullability on the ID.
    let instance = Type::instance(db, env, class);
    let related_model = field_ty
        .try_call_dunder_get(db, env, Some(instance), instance.to_meta_type(db, env))
        .ok()??
        .return_type
        .filter_union(db, env, |ty| !ty.is_none(db));

    // When `to_field` names another relation, its `<field>_id` attribute holds the stored
    // value. Inspect the field before descriptor binding turns it into a model instance.
    let target_field = |name: &str| {
        related_model
            .class_member(db, env, name)
            .place
            .ignore_possibly_undefined()
    };

    let mut name = metadata
        .to_field
        .clone()
        .unwrap_or_else(|| Name::new_static("pk"));
    let mut field = target_field(&name);
    if field.is_some_and(|ty| is_field_type(db, env, ty, KnownClass::DjangoForeignKey)) {
        name = Name::concat(&[&name, "_id"]);
        field = target_field(&name);
    }
    let read_ty = related_model
        .member(db, env, &name)
        .place
        .ignore_possibly_undefined()?;
    let write_ty = field.map_or(read_ty, |field| {
        field_write_type(db, env, related_model, field, read_ty)
    });

    let with_nullability = |ty: Type<'db>| {
        if metadata.null {
            UnionType::from_elements(db, env, [ty, Type::none(db, env)])
        } else {
            ty.filter_union(db, env, |ty| !ty.is_none(db))
        }
    };
    Some(writable_property(
        db,
        env,
        instance,
        with_nullability(read_ty),
        with_nullability(write_ty),
    ))
}

/// Synthesize `get_<field>_display()` for fields with `choices` defined.
fn display_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: ClassType<'db>,
) -> Type<'db> {
    // Construct `def get_<field>_display(self: MyModel) -> str`.
    let self_ty = Type::instance(db, env, class);
    let signature = Signature::new(
        Parameters::standard([
            Parameter::positional_or_keyword(Name::new_static("self")).with_annotated_type(self_ty)
        ]),
        KnownClass::Str.to_instance(db, env),
    );
    Type::function_like_callable(db, signature)
}

/// Synthesize `get_next_by_<field>()` and `get_previous_by_<field>()` for non-nullable date fields.
fn date_navigation_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: ClassType<'db>,
) -> Type<'db> {
    // Construct `def get_{next,previous}_by_<field>(self: Self, /, **kwargs: Any) -> Self`.
    let self_typevar = BoundTypeVarInstance::synthetic_self(
        db,
        SelfTypeVarOrigin::Class(class.class_literal(db)),
        Type::instance(db, env, class),
        BindingContext::Synthetic(env.program(db)),
    );
    let self_ty = Type::TypeVar(self_typevar);
    let generic_context = GenericContext::from_typevar_instances(db, env, [self_typevar]);
    let signature = Signature::new_generic(
        Some(generic_context),
        Parameters::standard([
            Parameter::positional_only(Some(Name::new_static("self"))).with_annotated_type(self_ty),
            Parameter::keyword_variadic(Name::new_static("kwargs"))
                .with_annotated_type(Type::any()),
        ]),
        self_ty,
    );
    Type::function_like_callable(db, signature)
}
