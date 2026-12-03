# Django field values

The type of a model field's value depends on how the field is declared.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Annotated fields

The arguments of a field determine its value types, also when the field has an annotation.
`null=True` adds `None` to them, so a nullable field does not match an annotation without `None`:

```py
from django.db import models

class Settings(models.Model):
    # error: [invalid-assignment] "Object of type `BooleanField[bool | None, bool | None]` is not assignable to `BooleanField[bool, bool]`"
    enabled: models.BooleanField = models.BooleanField(null=True)
    # error: [invalid-assignment] "Object of type `CharField[str | int | None, str | None]` is not assignable to `CharField[str | int, str]`"
    code: models.CharField = models.CharField(max_length=5, null=True)
    # error: [invalid-assignment] "Object of type `BooleanField[bool | None, bool | None]` is not assignable to `BooleanField[bool, bool] | None`"
    visible: models.BooleanField | None = models.BooleanField(null=True)
```

The annotation still determines the type of the attribute:

```py
def _(settings: Settings):
    reveal_type(settings.enabled)  # revealed: bool
```

An annotation such as `models.BooleanField | None` adds `None` to the attribute, not to the values
of the field: it means `BooleanField[bool, bool] | None`, which a nullable field does not match. A
field whose annotation does not match is still a field of the model. Its name is a keyword of the
constructor, `create()` and `update()`, and a field name in queries:

```py
class Shelf(models.Model):
    # error: [invalid-assignment] "Object of type `BooleanField[bool | None, bool | None]` is not assignable to `BooleanField[bool, bool] | None`"
    is_active: models.BooleanField | None = models.BooleanField(null=True)
    # error: [invalid-assignment] "Object of type `IntegerField[float | str | None, int | None]` is not assignable to `IntegerField[float | str, int] | None`"
    limit: models.IntegerField | None = models.IntegerField(null=True, blank=True)

class Member(models.Model):
    shelf = models.ForeignKey(Shelf, on_delete=models.CASCADE)

def _():
    Shelf(is_active=True)  # ok
    Shelf(is_active=None)  # ok
    Shelf.objects.create(limit=1)  # ok
    Shelf.objects.update(is_active=False, limit=2)  # ok
    Shelf.objects.filter(limit__gt=1).values("is_active")  # ok
    Member.objects.values_list("shelf__limit")  # ok
```

The keywords take the values of the field that the call creates, not those of the annotation. A
nullable field accepts `None` even if its annotation leaves `None` out, so the mistake is reported
once, at the declaration:

```py
class Volume(models.Model):
    # error: [invalid-assignment] "Object of type `CharField[str | int | None, str | None]` is not assignable to `CharField[str | int, str]`"
    subtitle: models.CharField = models.CharField(max_length=10, null=True)
    # error: [invalid-assignment] "Object of type `ForeignKey[Shelf | None, Shelf | None]` is not assignable to `ForeignKey[Shelf, Shelf]`"
    shelf: "models.ForeignKey[Shelf, Shelf]" = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(volume: Volume):
    reveal_type(volume.subtitle)  # revealed: str
    reveal_type(volume.shelf_id)  # revealed: int | None

    Volume(subtitle=None, shelf=None)  # ok
    Volume.objects.create(subtitle=None, shelf=None)  # ok
    Volume.objects.update(subtitle=None, shelf=None)  # ok
    Volume.objects.update(subtitle=models.F("subtitle"), shelf=models.F("shelf"))  # ok
    Volume(shelf=models.F("shelf"))  # error: [invalid-argument-type] "Expected `Shelf | None`, found `F`"

async def _():
    await Volume.objects.acreate(subtitle=None)  # ok
    await Volume.objects.aupdate(subtitle=None)  # ok
```

An annotation that the field matches, but that narrows its types, decides the types of the keywords.
Here the field comes from a function whose return type leaves the types open:

```py
from typing import Any

def char_field() -> models.CharField[Any, Any]:
    return models.CharField(max_length=5)

class Leaflet(models.Model):
    title: "models.CharField[str, str]" = char_field()  # ok

def _():
    Leaflet(title="Dune")  # ok
    Leaflet(title=1)  # error: [invalid-argument-type]
    Leaflet.objects.update(title=1)  # error: [invalid-argument-type]
```

An annotation that includes `None`, an annotation of a non-nullable field, and a field without an
annotation are fine:

```py
from typing import Any

class Preferences(models.Model):
    enabled: models.BooleanField[bool | None, bool | None] = models.BooleanField(null=True)  # ok
    code: "models.CharField[str | int | None, str | None]" = models.CharField(max_length=5, null=True)  # ok
    archived: models.BooleanField = models.BooleanField(null=False)  # ok
    hidden: models.BooleanField = models.BooleanField()  # ok
    pinned = models.BooleanField(null=True)  # ok
    loose: models.Field = models.BooleanField(null=True)  # ok
    anything: Any = models.BooleanField(null=True)  # ok

def _(preferences: Preferences):
    reveal_type(preferences.enabled)  # revealed: bool | None
    reveal_type(preferences.pinned)  # revealed: bool | None
```

Each of them is a field of the model, also the one whose annotation is `Any`:

```py
Preferences(anything=None, loose=None)  # ok
Preferences.objects.filter(anything__isnull=True).values("anything")  # ok
```

`null=True` also adds `None` to the values of the base class `Field`, whose value types are `Any`:

```py
class Attachment(models.Model):
    payload = models.Field(null=True)

def _(attachment: Attachment):
    reveal_type(attachment.payload)  # revealed: Any | None
```

`null` must be a literal for the stubs to choose a nullable type. Otherwise the annotation is used:

```py
def make_flag(nullable: bool) -> None:
    flag: models.BooleanField = models.BooleanField(null=nullable)  # error: [deprecated]
```

`null=True` also decides over explicit type arguments in the call that leave out `None`, because a
`NULL` column reads as `None` whatever the call says:

```py
class Profile(models.Model):
    # error: [invalid-assignment] "Object of type `BooleanField[bool | None, bool | None]` is not assignable to `BooleanField[bool, bool]`"
    confirmed: models.BooleanField = models.BooleanField[bool, bool](null=True)
    seen = models.BooleanField[bool, bool](null=True)

def _(profile: Profile):
    reveal_type(profile.seen)  # revealed: bool | None
```

A field subclass that declares its type arguments, and a field that converts its values, keep their
types:

```py
class StrictBooleanField(models.BooleanField[bool, bool]): ...

class ListField(models.CharField):
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class Catalog(models.Model):
    strict: StrictBooleanField = StrictBooleanField(null=True)  # ok
    tags: ListField = ListField(max_length=100, null=True)  # ok
```

A nullable foreign key holds `None` as well:

```py
class Author(models.Model):
    pass

class Book(models.Model):
    editor: "models.ForeignKey[Author | None, Author | None]" = models.ForeignKey(
        Author, null=True, on_delete=models.SET_NULL
    )  # ok
    # error: [invalid-assignment] "Object of type `ForeignKey[Author | None, Author | None]` is not assignable to `ForeignKey[Author, Author]`"
    author: "models.ForeignKey[Author, Author]" = models.ForeignKey(Author, null=True, on_delete=models.SET_NULL)
```

A `FileField` reads as a `FieldFile` even for a `NULL` column, so `null=True` does not change its
types:

```py
class Upload(models.Model):
    document: models.FileField = models.FileField(null=True)  # ok
```

An inherited annotation is the type context of an unannotated field in a subclass:

```py
class Publication(models.Model):
    is_public: models.BooleanField = models.BooleanField(default=False)

    class Meta:
        abstract = True

class Pamphlet(Publication):
    # error: [invalid-assignment] "Object of type `BooleanField[bool | None, bool | None]` is not assignable to `BooleanField[bool, bool]`"
    is_public = models.BooleanField(null=True)
```

The same applies to a field outside a model:

```py
class Defaults:
    # error: [invalid-assignment] "Object of type `BooleanField[bool | None, bool | None]` is not assignable to `BooleanField[bool, bool]`"
    enabled: models.BooleanField = models.BooleanField(null=True)

def _():
    # error: [invalid-assignment] "Object of type `BooleanField[bool | None, bool | None]` is not assignable to `BooleanField[bool, bool]`"
    flag: models.BooleanField = models.BooleanField(null=True)
    other = models.BooleanField(null=True)
    reveal_type(other)  # revealed: BooleanField[bool | None, bool | None]
```

## Field assignments

django-stubs declares the types that a field accepts on assignment. They are wider than the field's
value type, because Django converts the value when it saves the instance:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)
    pages = models.IntegerField()

def _(book: Book):
    book.title = 3  # ok
    book.pages = "300"  # ok
    book.title = None  # error: [invalid-assignment]
    book.pages = None  # error: [invalid-assignment]
```

The automatic primary key accepts a string for the same reason:

```py
def _(book: Book):
    book.id = "1"  # ok
```

A field also accepts a query expression, which Django turns into SQL when it saves the instance:

```py
def _(book: Book):
    book.pages = models.F("pages") + 1  # ok
    book.title = models.Value("Dune")  # ok
```

`update()` and `aupdate()` set the fields in the database, so their keywords accept the same values
as an assignment, including expressions:

```py
def _():
    Book.objects.update(title=models.F("title"), pages=models.F("pages") + 1)  # ok
    Book.objects.filter(pages=0).update(title=models.Value("Untitled"))  # ok
    Book.objects.update(title=None)  # error: [invalid-argument-type]

async def _():
    await Book.objects.aupdate(pages=models.F("pages") + 1)  # ok
```

The constructor and `create()` store the value on the instance as an assignment does, and Django
resolves an expression when it inserts the row. An expression that refers to a column, such as
`F("pages")`, raises a `ValueError` at that point, because the row does not exist yet, but we do not
distinguish such expressions from the others:

```py
def _():
    Book(title=models.Value("Dune"), pages=models.Value(412))  # ok
    Book.objects.create(title=models.Value("Dune"), pages=412)  # ok
    Book(pages=None)  # error: [invalid-argument-type]
```

A foreign key is different. The constructor and `create()` assign it through Django's relation
descriptor, which raises a `ValueError` for a value that is neither a model instance nor `None`.
`update()` writes the column directly, so it accepts an expression:

```py
class Author(models.Model):
    name = models.CharField(max_length=100)

class Novel(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

def _(author: Author):
    Novel(author=author)  # ok
    Novel(author=models.F("author"))  # error: [invalid-argument-type]
    Novel.objects.create(author=models.Value(1))  # error: [invalid-argument-type]
    Novel.objects.update(author=models.F("author"))  # ok
```

The `<field>_id` keyword of a foreign key accepts any value:

```py
def _():
    Novel(author_id=models.F("author_id"))  # ok
    Novel.objects.update(author_id=models.F("author_id"))  # ok
```

## Fields that convert their values

A field class gives its values their Python type in `from_db_value()` and `to_python()`. When a
subclass of a Django field overrides them without type arguments for the field class it extends, its
values have the return type that `from_db_value()` declares. Without a declared type, as in
django-multiselectfield's `MultiSelectField`, they have the type `Any`. Any value can be assigned,
because the field converts it when it is saved:

```py
from typing import Any

from django.db import models

class ListField(models.CharField):
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class ChoiceListField(models.CharField):
    def from_db_value(self, value, expression, connection):
        return value.split(",")

class Book(models.Model):
    genres = ListField(max_length=100)
    flags = ChoiceListField(max_length=100)

def _(book: Book):
    reveal_type(book.genres)  # revealed: list[str]
    reveal_type(book.flags)  # revealed: Any
    book.genres = ["fiction"]  # ok
    book.flags = ["new"]  # ok
    Book(genres=["fiction"], flags=["new"])  # ok
    Book.objects.create(genres=["fiction"])  # ok
    Book.objects.update(flags=["new"])  # ok
```

A subclass that declares the types of its values keeps them, and so does a subclass that only
changes how values are saved:

```py
class TypedListField(models.CharField[list[str], list[str]]):
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class LowercaseField(models.CharField):
    def get_prep_value(self, value: Any) -> Any:
        return str(value).lower()

class Magazine(models.Model):
    topics = TypedListField(max_length=100)
    code = LowercaseField(max_length=10)

def _(magazine: Magazine):
    reveal_type(magazine.topics)  # revealed: list[str]
    reveal_type(magazine.code)  # revealed: str
    magazine.code = ["x"]  # error: [invalid-assignment]
```

Without a return type on `from_db_value()`, the values have the return type that `to_python()`
declares:

```py
class TagListField(models.CharField):
    def from_db_value(self, value, expression, connection):
        return value.split(",")

    def to_python(self, value: Any) -> list[str]:
        return str(value).split(",")

class Article(models.Model):
    tags = TagListField(max_length=100)

def _(article: Article):
    reveal_type(article.tags)  # revealed: list[str]
```

An overloaded conversion method, or one whose decorator replaces the function, has no single
declared return type, so it counts as a method without one:

```py
import functools
from typing import overload

class CodeListField(models.CharField):
    @overload
    def from_db_value(self, value: None, expression: Any, connection: Any) -> None: ...
    @overload
    def from_db_value(self, value: str, expression: Any, connection: Any) -> list[int]: ...
    def from_db_value(self, value: str | None, expression: Any, connection: Any) -> list[int] | None:
        return None if value is None else [int(code) for code in value.split(",")]

    def to_python(self, value: Any) -> list[int]:
        return [int(code) for code in str(value).split(",")]

class CachedListField(models.CharField):
    @functools.cache
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class Catalog(models.Model):
    codes = CodeListField(max_length=100)
    names = CachedListField(max_length=100)

def _(catalog: Catalog):
    reveal_type(catalog.codes)  # revealed: list[int]
    reveal_type(catalog.names)  # revealed: Any
```
