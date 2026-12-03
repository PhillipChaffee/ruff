# Django model constructors and exceptions

Django generates a constructor and exception classes for each model.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Constructor arguments

Besides its fields, a model accepts keywords for the primary key, for the ID attribute of a foreign
key, and for its properties:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    title = models.CharField(max_length=200)
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

    @property
    def label(self) -> str:
        return self.title

    @label.setter
    def label(self, value: str) -> None:
        self.title = value

def _(author: Author):
    Book(id=1, title="Dune", author=author)  # ok
    Book(pk=1, author_id=author.pk, label="Dune")  # ok

    Book(author="Frank Herbert")  # error: [invalid-argument-type]
    Book(describe="Dune")  # error: [unknown-argument]
```

Positional arguments are not checked:

```py
Book(1, "Dune", 1)  # ok
```

A model also accepts the fields of its base classes, and the link to a concrete parent:

```py
class Timestamped(models.Model):
    created = models.DateTimeField()

    class Meta:
        abstract = True

class Ebook(Book, Timestamped):
    size = models.IntegerField()

def _(book: Book):
    Ebook(title="Dune", created="2024-01-01", size=1, book_ptr=book)  # ok
    Ebook(size=None)  # error: [invalid-argument-type]
    Ebook(pages=1)  # error: [unknown-argument]
```

A model that defines `__init__` is checked against that method instead:

```py
from typing import Any

class Custom(models.Model):
    title = models.CharField(max_length=200)

    def __init__(self, *args: Any, source: str = "", **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)

class CustomChild(Custom):
    pass

Custom(source="import", anything=1)  # ok
CustomChild(source="import", anything=1)  # ok
```

A base class whose type we do not know can add fields and properties, so a model with such a base
keeps the declared constructor, which accepts any keyword:

```py
def mixin() -> Any: ...

class Tracked(mixin(), models.Model):
    title = models.CharField(max_length=200)

Tracked(tracked_at="2024-01-01")  # ok
```

`create()` and `acreate()` pass their keywords to the constructor, so they are checked in the same
way:

```py
def _(author: Author):
    reveal_type(Book.objects.create(title="Dune", author=author))  # revealed: Book
    Book.objects.create(titel="Dune")  # error: [unknown-argument]
    Book.objects.create(author="Frank Herbert")  # error: [invalid-argument-type]

    Custom.objects.create(source="import", anything=1)  # ok

async def _():
    await Book.objects.acreate(titel="Dune")  # error: [unknown-argument]
```

So does `create()` on a `QuerySet`:

```py
def _():
    Book.objects.filter(title="Dune").create(titel="Dune")  # error: [unknown-argument]
```

`update()` does not call the constructor, so it takes the fields of a model that defines `__init__`,
not the parameters of that method:

```py
Custom.objects.update(title="Dune")  # ok
Custom.objects.update(source="import")  # error: [unknown-argument]
```

The same holds for a model that inherits `__init__`:

```py
CustomChild.objects.update(title="Dune")  # ok
CustomChild.objects.update(source="import")  # error: [unknown-argument]
```

The model's properties are keywords, but not the attributes that every object has:

```py
Book(__class__=Book)  # error: [unknown-argument]
```

## Model exceptions

Every model has its own `DoesNotExist` exception, a subclass of `ObjectDoesNotExist`, and its own
`MultipleObjectsReturned` exception:

```py
from django.core.exceptions import MultipleObjectsReturned, ObjectDoesNotExist
from django.db import models

class Book(models.Model):
    pass

class Author(models.Model):
    pass

reveal_type(Book.DoesNotExist)  # revealed: <class 'DoesNotExist'>
reveal_type(Book.MultipleObjectsReturned)  # revealed: <class 'MultipleObjectsReturned'>

def _(book: Book):
    reveal_type(book.DoesNotExist)  # revealed: <class 'DoesNotExist'>

try:
    Book.objects.get(pk=1)
except Book.DoesNotExist as error:
    reveal_type(error)  # revealed: DoesNotExist
```

The exceptions of different models are different classes:

```py
def _(not_found: Book.DoesNotExist, duplicate: Book.MultipleObjectsReturned):
    error: ObjectDoesNotExist = not_found  # ok
    other: Author.DoesNotExist = not_found  # error: [invalid-assignment]
    base: MultipleObjectsReturned = duplicate  # ok
```

A model that inherits from a concrete model has exceptions that inherit from the parent's. An
abstract model has no exceptions of its own:

```py
class Ebook(Book):
    pass

class Publication(models.Model):
    class Meta:
        abstract = True

def _(not_found: Ebook.DoesNotExist):
    error: Book.DoesNotExist = not_found  # ok

reveal_type(Publication.DoesNotExist)  # revealed: type[ObjectDoesNotExist]
```
