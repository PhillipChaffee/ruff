# Django field values

django-stubs declares the value types of Django's own field classes. A field class outside Django
can change them by converting its values, and a field's `name` argument changes the attribute that
holds its value.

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
whatever `from_db_value()` returns. A subclass of `ForeignKey` that overrides `from_db_value()`
keeps the value types that the stubs give `ForeignKey`, which are `Any` for a subclass without type
arguments:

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
    # TODO: Infer `Author` for `book.author`.
    reveal_type(book.author)  # revealed: Any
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
