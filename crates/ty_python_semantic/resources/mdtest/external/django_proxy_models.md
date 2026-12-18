# Django proxy models

A proxy model has no database table of its own. It shares the table of its concrete model, the
nearest base model that is neither abstract nor a proxy model.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
```

## Foreign key to a proxy model

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookProxy(Book):
    class Meta:
        proxy = True
```

A foreign key to a proxy model reads as the proxy model. Django checks an assigned instance only
against the concrete model, so the foreign key accepts any instance of `Book`, whether its target is
given as a class or as a string:

```py
class Reader(models.Model):
    favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)
    wish = models.ForeignKey("BookProxy", null=True, on_delete=models.SET_NULL)

def _(reader: Reader, book: Book):
    reveal_type(reader.favourite)  # revealed: BookProxy
    reveal_type(reader.wish)  # revealed: BookProxy | None

    reader.favourite = book  # ok
    reader.wish = book  # ok
    Reader(favourite=book, wish=book)  # ok
```

We still reject an instance of any other model:

```py
def _(reader: Reader):
    reader.favourite = reader  # error: [invalid-assignment]
```

A proxy of a proxy model has the same concrete model:

```py
class BookProxyProxy(BookProxy):
    class Meta:
        proxy = True

class Collector(models.Model):
    pick = models.ForeignKey(BookProxyProxy, on_delete=models.CASCADE)

def _(collector: Collector, book: Book):
    collector.pick = book  # ok
```

The same holds for a one-to-one field, and for a nullable foreign key whose target is a class:

```py
class Loan(models.Model):
    book = models.OneToOneField(BookProxy, on_delete=models.CASCADE)
    previous = models.ForeignKey(BookProxy, null=True, on_delete=models.SET_NULL, related_name="+")

def _(loan: Loan, book: Book):
    reveal_type(loan.book)  # revealed: BookProxy
    reveal_type(loan.previous)  # revealed: BookProxy | None

    loan.book = book  # ok
    loan.previous = book  # ok
    loan.previous = None  # ok
```

## Foreign key to a proxy model on an abstract model

A concrete model that inherits such a foreign key from an abstract model accepts the concrete model
of the target too:

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookProxy(Book):
    class Meta:
        proxy = True

class Borrower(models.Model):
    favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)

    class Meta:
        abstract = True

class Reader(Borrower):
    pass

def _(reader: Reader, book: Book):
    reveal_type(reader.favourite)  # revealed: BookProxy

    reader.favourite = book  # ok
```

## Proxy model with an abstract base

A proxy model can also inherit from abstract models without fields. Such a model is not the concrete
model, even when it comes first in the MRO:

```py
from django.db import models

class Labelled(models.Model):
    def label(self) -> str:
        return self.__class__.__name__

    class Meta:
        abstract = True

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookProxy(Labelled, Book):
    class Meta:
        proxy = True

class Reader(models.Model):
    favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)

def _(reader: Reader, book: Book):
    reader.favourite = book  # ok
```

## Proxy model with a mixin

A proxy model can also inherit from classes that are not models. Such a class is not the concrete
model, even when it comes first in the MRO:

```py
from django.db import models

class Labelled:
    def label(self) -> str:
        return self.__class__.__name__

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookProxy(Labelled, Book):
    class Meta:
        proxy = True

class Reader(models.Model):
    favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)

def _(reader: Reader, book: Book):
    reader.favourite = book  # ok
```

## Proxy option inherited by the `Meta` class

Django reads the options of a model from its `Meta` class, including the options that the `Meta`
class inherits from its bases:

```py
from django.db import models

class ProxyOptions:
    proxy = True

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookProxy(Book):
    class Meta(ProxyOptions):
        pass

class Reader(models.Model):
    favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)

def _(reader: Reader, book: Book):
    reader.favourite = book  # ok
```
