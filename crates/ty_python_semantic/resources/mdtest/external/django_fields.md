# Django field values

django-stubs declares the value types of Django's own field classes. A field class outside Django
can change them by converting its values, and a field's `name` argument changes the attribute that
holds its value. The keywords of `update()` and `create()` take the values of the fields that they
name.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
```

## Field that converts its values

Django converts a value read from the database with the field's `from_db_value()`. A subclass of a
Django field that overrides it, without type arguments for the field class it extends, reads values
of the type that `from_db_value()` returns. Any value can be assigned, because the field converts it
when the instance is saved:

```py
from typing import Any

from django.db import models

class ListField(models.CharField):
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class Book(models.Model):
    genres = ListField(max_length=100)

def _(book: Book):
    reveal_type(book.genres)  # revealed: list[str]
    book.genres = ["fiction"]  # ok
```

## Conversion method without a return type

Without a declared return type, as in django-multiselectfield's `MultiSelectField`, the values have
the type `Any`, and any value can be assigned:

```py
from django.db import models

class ChoiceListField(models.CharField):
    def from_db_value(self, value, expression, connection):
        return value.split(",")

class Book(models.Model):
    flags = ChoiceListField(max_length=100)

def _(book: Book):
    reveal_type(book.flags)  # revealed: Any
    book.flags = ["new"]  # ok
```

## Return type of `to_python()`

Without a return type on `from_db_value()`, the values have the return type of `to_python()`, which
Django calls to convert a value when the model is validated:

```py
from typing import Any

from django.db import models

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

## Overloaded `from_db_value()`

An overloaded `from_db_value()` has no single declared return type, so it counts as a method without
one, and the values have the return type of `to_python()`:

```py
from typing import Any, overload

from django.db import models

class CodeListField(models.CharField):
    @overload
    def from_db_value(self, value: None, expression: Any, connection: Any) -> None: ...
    @overload
    def from_db_value(self, value: str, expression: Any, connection: Any) -> list[int]: ...
    def from_db_value(self, value: str | None, expression: Any, connection: Any) -> list[int] | None:
        return None if value is None else [int(code) for code in value.split(",")]

    def to_python(self, value: Any) -> list[int]:
        return [int(code) for code in str(value).split(",")]

class Catalog(models.Model):
    codes = CodeListField(max_length=100)

def _(catalog: Catalog):
    reveal_type(catalog.codes)  # revealed: list[int]
```

## Decorated `from_db_value()`

A decorator that replaces `from_db_value()` with something other than a function leaves it without a
declared return type, so the values have the type `Any`:

```py
import functools
from typing import Any

from django.db import models

class CachedListField(models.CharField):
    @functools.cache
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class Catalog(models.Model):
    names = CachedListField(max_length=100)

def _(catalog: Catalog):
    reveal_type(catalog.names)  # revealed: Any
```

## Field class with type arguments

A subclass that passes type arguments to the field class it extends keeps them, even when it
converts its values. Assignments are checked against its declared input type:

```py
from typing import Any

from django.db import models

class TypedListField(models.CharField[list[str], list[str]]):
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class Magazine(models.Model):
    topics = TypedListField(max_length=100)

def _(magazine: Magazine):
    reveal_type(magazine.topics)  # revealed: list[str]
    magazine.topics = "fiction"  # error: [invalid-assignment]
```

## Field class without conversion methods

A subclass that only changes how values are saved keeps the value types of the field class it
extends:

```py
from typing import Any

from django.db import models

class LowercaseField(models.CharField):
    def get_prep_value(self, value: Any) -> Any:
        return str(value).lower()

class Magazine(models.Model):
    code = LowercaseField(max_length=10)

def _(magazine: Magazine):
    reveal_type(magazine.code)  # revealed: str
    magazine.code = ["x"]  # error: [invalid-assignment]
```

## Foreign key that converts its values

A foreign key reads as an instance of its related model, which Django looks up from the stored key,
whatever `from_db_value()` returns. This includes a subclass of `ForeignKey` that overrides
`from_db_value()`:

```py
from typing import Any

from django.db import models

class Author(models.Model):
    pass

class AuthorKey(models.ForeignKey):
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> int:
        return int(value)

class Book(models.Model):
    author = AuthorKey(Author, on_delete=models.CASCADE)

def _(book: Book):
    reveal_type(book.author)  # revealed: Author
```

## Renamed field

The `name` argument gives the field's attribute another name. Assignments to that attribute are
checked against the field's input type:

```py
from django.db import models

class Article(models.Model):
    views = models.IntegerField(name="view_count")

def _(article: Article):
    article.view_count = 2  # ok
    article.view_count = None  # error: [invalid-assignment]
```

## Field outside a model

Django adds fields only to model classes. In any other class, a field is an ordinary class
attribute, even when its `name` argument or its class would change it on a model:

```py
from typing import Any

from django.db import models

class ListField(models.CharField):
    def from_db_value(self, value: Any, expression: Any, connection: Any) -> list[str]:
        return value.split(",")

class Counters:
    views = models.IntegerField(name="view_count")
    genres = ListField(max_length=100)

Counters.views  # ok
reveal_type(Counters().genres)  # revealed: ListField
```

## Query expressions in `update()` and `create()`

`update()` and `aupdate()` set the fields in the database, so their keywords accept the same values
as an assignment to the field, including query expressions:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)
    pages = models.IntegerField()

def _():
    Book.objects.update(title=models.F("title"), pages=models.F("pages") + 1)  # ok
    Book.objects.filter(pages=0).update(title=models.Value("Untitled"))  # ok
    Book.objects.update(title=None)  # error: [invalid-argument-type]

async def _():
    await Book.objects.aupdate(pages=models.F("pages") + 1)  # ok
```

`create()` stores the values on a new instance, as the constructor does, and Django resolves an
expression when it inserts the row:

```py
def _():
    Book.objects.create(title=models.Value("Dune"), pages=412)  # ok
```

## Foreign key in `update()` and `create()`

`create()` passes a foreign key to the constructor, which assigns it through Django's relation
descriptor and raises a `ValueError` for a query expression. `update()` writes the column directly,
so it accepts an expression for the foreign key and for its `<field>_id`:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Novel(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

def _():
    Novel.objects.create(author=models.Value(1))  # error: [invalid-argument-type]
    Novel.objects.update(author=models.F("author"))  # ok
    Novel.objects.update(author_id=models.F("author_id"))  # ok
```

## Annotated field in `update()`

An annotation that the field matches, but that narrows its types, decides the values that `update()`
accepts:

```py
from typing import Any

from django.db import models

def char_field() -> models.CharField[Any, Any]:
    return models.CharField(max_length=5)

class Leaflet(models.Model):
    title: "models.CharField[str, str]" = char_field()

Leaflet.objects.update(title=1)  # error: [invalid-argument-type]
```
