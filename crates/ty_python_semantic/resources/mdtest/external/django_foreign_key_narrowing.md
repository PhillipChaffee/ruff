# Narrowing a Django foreign key by its ID

A check on a foreign key's ID attribute also tells us whether the related object is `None`.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Narrowing a foreign key by its ID

Code often checks the ID of a nullable foreign key, because that needs no database query. When the
ID is set, the related object exists:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    reveal_type(book.shelf)  # revealed: Shelf | None

    if book.shelf_id:  # error: [truthiness-test-of-none-union]
        reveal_type(book.shelf)  # revealed: Shelf

    if book.shelf_id is not None:
        reveal_type(book.shelf)  # revealed: Shelf
    else:
        reveal_type(book.shelf)  # revealed: None
```

An ID of `0` is falsy but can refer to a row, so a falsy ID does not narrow the foreign key:

```py
def _(book: Book):
    if not book.shelf_id:  # error: [truthiness-test-of-none-union]
        reveal_type(book.shelf)  # revealed: Shelf | None
```

The check can be part of a boolean expression:

```py
def _(book: Book):
    if book.shelf_id is not None and book.shelf.label:
        reveal_type(book.shelf)  # revealed: Shelf

    if book.shelf_id is None or book.shelf.label:
        reveal_type(book.shelf)  # revealed: Shelf | None
    else:
        reveal_type(book.shelf)  # revealed: Shelf
```

An `assert` or an early return narrows the code that follows:

```py
def _(book: Book):
    assert book.shelf_id is not None
    reveal_type(book.shelf)  # revealed: Shelf

def _(book: Book) -> str:
    if book.shelf_id is None:
        return ""
    reveal_type(book.shelf)  # revealed: Shelf
    return book.shelf.label
```

The check also narrows the foreign key of `self` in a method of the model:

```py
class Novel(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

    def shelf_label(self) -> str:
        if self.shelf_id is not None:
            reveal_type(self.shelf)  # revealed: Shelf
            return self.shelf.label
        return ""
```

A nullable `OneToOneField` is a foreign key too, and a model inherits the foreign keys of its
parent:

```py
class Edition(Book):
    cover = models.OneToOneField(Shelf, null=True, on_delete=models.SET_NULL, related_name="+")

def _(edition: Edition):
    if edition.cover_id is not None:
        reveal_type(edition.cover)  # revealed: Shelf
    if edition.shelf_id is not None:
        reveal_type(edition.shelf)  # revealed: Shelf
```

The result of the check can be stored in a variable first:

```py
def _(book: Book):
    has_shelf = book.shelf_id is not None
    if has_shelf:
        reveal_type(book.shelf)  # revealed: Shelf
    if not has_shelf:
        reveal_type(book.shelf)  # revealed: None

def _(book: Book):
    no_shelf = book.shelf_id is None
    if no_shelf:
        reveal_type(book.shelf)  # revealed: None
    else:
        reveal_type(book.shelf)  # revealed: Shelf
```

A variable that holds the ID itself does not narrow the foreign key, and neither does a comparison
with `==` or `!=`:

```py
def _(book: Book):
    shelf_id = book.shelf_id
    if shelf_id is not None:
        reveal_type(book.shelf)  # revealed: Shelf | None

    if book.shelf_id != None:
        reveal_type(book.shelf)  # revealed: Shelf | None

    if book.shelf_id == 1:
        reveal_type(book.shelf)  # revealed: Shelf | None
```

Assigning to the instance or to the foreign key ends the narrowing. The foreign key is a descriptor,
so after an assignment to it, we use its declared type:

```py
def _(book: Book, other: Book):
    if book.shelf_id is not None:
        book = other
        reveal_type(book.shelf)  # revealed: Shelf | None

def _(book: Book):
    if book.shelf_id is not None:
        book.shelf = None
        reveal_type(book.shelf)  # revealed: Shelf | None
```

We do not notice an assignment to the ID after the check:

```py
def _(book: Book):
    if book.shelf_id is not None:
        book.shelf_id = None
        # TODO: Should be `Shelf | None`.
        reveal_type(book.shelf)  # revealed: Shelf
```
