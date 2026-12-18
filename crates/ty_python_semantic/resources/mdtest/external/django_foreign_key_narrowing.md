# Narrowing a Django foreign key by its ID

A check that a nullable foreign key's ID is set also tells us that the foreign key is not `None`.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
```

## ID compared with `None`

Code often checks the ID of a nullable foreign key instead of the foreign key itself, because that
needs no database query. While the ID is set, reading the foreign key returns the related object or
raises `Shelf.DoesNotExist`, so it is not `None`.

An ID of `None` does not make the foreign key `None`, because an unsaved related object has no ID
(see "Unsaved related object" below). The `else` branch keeps the declared type:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    reveal_type(book.shelf)  # revealed: Shelf | None

    if book.shelf_id is not None:
        reveal_type(book.shelf)  # revealed: Shelf
    else:
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## `None` on the left of the comparison

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    if None is not book.shelf_id:
        reveal_type(book.shelf)  # revealed: Shelf

    if None is book.shelf_id:
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## Truthy ID

A truthy ID is set, so it narrows the foreign key:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    if book.shelf_id:  # error: [truthiness-test-of-none-union]
        reveal_type(book.shelf)  # revealed: Shelf
```

## Falsy ID

An ID of `0` is falsy but can refer to a row, so a falsy ID does not narrow the foreign key:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    if not book.shelf_id:  # error: [truthiness-test-of-none-union]
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## Check in a boolean expression

The check narrows the operands that follow it in `and` and `or`, and the branch where the whole
expression proves that the ID is set:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    if book.shelf_id is not None and book.shelf.label:
        reveal_type(book.shelf)  # revealed: Shelf

    if book.shelf_id is None or book.shelf.label:
        reveal_type(book.shelf)  # revealed: Shelf | None
    else:
        reveal_type(book.shelf)  # revealed: Shelf
```

## Check in an `assert`

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    assert book.shelf_id is not None
    reveal_type(book.shelf)  # revealed: Shelf
```

## Early return when the ID is `None`

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book) -> str:
    if book.shelf_id is None:
        return ""
    reveal_type(book.shelf)  # revealed: Shelf
    return book.shelf.label
```

## Foreign key of `self` in a model method

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Novel(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

    def shelf_label(self) -> str:
        if self.shelf_id is not None:
            reveal_type(self.shelf)  # revealed: Shelf
            return self.shelf.label
        return ""
```

## One-to-one field

`OneToOneField` is a subclass of `ForeignKey`, so a nullable one-to-one field is narrowed the same
way:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Edition(models.Model):
    cover = models.OneToOneField(Shelf, null=True, on_delete=models.SET_NULL)

def _(edition: Edition):
    if edition.cover_id is not None:
        reveal_type(edition.cover)  # revealed: Shelf
```

## Inherited foreign key

A model inherits the foreign keys of its parent model:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

class Edition(Book):
    pass

def _(edition: Edition):
    if edition.shelf_id is not None:
        reveal_type(edition.shelf)  # revealed: Shelf
```

## Check stored in a variable

The result of the check can be stored in a variable first. As with a direct check, only the branch
where the ID is set narrows the foreign key:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    has_shelf = book.shelf_id is not None
    if has_shelf:
        reveal_type(book.shelf)  # revealed: Shelf
    if not has_shelf:
        reveal_type(book.shelf)  # revealed: Shelf | None

def _(book: Book):
    no_shelf = book.shelf_id is None
    if no_shelf:
        reveal_type(book.shelf)  # revealed: Shelf | None
    else:
        reveal_type(book.shelf)  # revealed: Shelf
```

## Variable that holds the ID

A check of a variable that holds the ID does not narrow the foreign key:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    shelf_id = book.shelf_id
    if shelf_id is not None:
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## Other comparisons

Only an `is` or `is not` comparison with `None` narrows the foreign key:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book, shelf_id: int):
    if book.shelf_id != None:
        reveal_type(book.shelf)  # revealed: Shelf | None

    if book.shelf_id == 1:
        reveal_type(book.shelf)  # revealed: Shelf | None

    if book.shelf_id is shelf_id:
        pass
    else:
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## Field that is not a foreign key

A check of an attribute whose name ends in `_id` narrows the attribute without the suffix only when
that attribute is a foreign key:

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, null=True)
    isbn_id = models.IntegerField(null=True)

def _(book: Book):
    if book.isbn_id is not None:
        reveal_type(book.isbn)  # revealed: str | None
```

## Assignment to the instance

Assigning to the instance ends the narrowing:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book, other: Book):
    if book.shelf_id is not None:
        book = other
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## Assignment to the foreign key

Assigning to the foreign key ends the narrowing. The foreign key is a descriptor, so after an
assignment to it, we use its declared type:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    if book.shelf_id is not None:
        book.shelf = None
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## Assignment to the foreign key after a stored check

Assigning to the foreign key also ends the narrowing by a check that was stored in a variable before
the assignment:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    has_shelf = book.shelf_id is not None
    book.shelf = None
    if has_shelf:
        reveal_type(book.shelf)  # revealed: Shelf | None
```

An assignment later in a loop body reaches the check in the next iteration:

```py
def _(book: Book):
    has_shelf = book.shelf_id is not None
    for _ in range(3):
        if has_shelf:
            reveal_type(book.shelf)  # revealed: Shelf | None
        book.shelf = None
```

## Unsaved related object

Assigning an unsaved object to the foreign key stores the object's `pk`, which is `None`, as the ID,
and caches the object. Reading the foreign key returns the cached object, so a check that the ID is
`None` does not narrow the foreign key to `None`. As after any assignment to the foreign key, we use
its declared type:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    book.shelf = Shelf()
    if book.shelf_id is None:
        reveal_type(book.shelf)  # revealed: Shelf | None
```

## Assignment to the ID

Assigning to the ID clears the cached related object, so the narrowing no longer holds. We do not
notice such an assignment:

```py
from django.db import models

class Shelf(models.Model):
    label = models.CharField(max_length=20)

class Book(models.Model):
    shelf = models.ForeignKey(Shelf, null=True, on_delete=models.SET_NULL)

def _(book: Book):
    if book.shelf_id is not None:
        book.shelf_id = None
        # TODO: Infer `Shelf | None` for `book.shelf` after its ID is reassigned.
        reveal_type(book.shelf)  # revealed: Shelf
```
