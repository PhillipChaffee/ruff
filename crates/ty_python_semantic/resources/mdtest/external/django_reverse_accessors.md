# Django reverse accessors

A relation adds an accessor to the model it points to.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Reverse accessors

A `OneToOneField` adds a reverse accessor that returns the single related instance. Its default name
is the lowercase source model name, without `_set`:

```py
from django.db import models

class Author(models.Model):
    pass

class Profile(models.Model):
    author = models.OneToOneField(Author, on_delete=models.CASCADE)

def _(author: Author):
    reveal_type(author.profile)  # revealed: Profile
```

A subclass of `OneToOneField` also adds a reverse accessor without `_set`:

```py
class BadgeLink(models.OneToOneField):
    pass

class Badge(models.Model):
    author = BadgeLink(Author, on_delete=models.CASCADE)

def _(author: Author):
    reveal_type(author.badge)  # revealed: Badge
```

A `related_name` on an abstract model can contain `%(class)s`, which Django replaces with the
lowercase name of each concrete subclass:

```py
class Publication(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE, related_name="%(class)ss")

    class Meta:
        abstract = True

class Book(Publication):
    pass

def _(author: Author):
    reveal_type(author.books)  # revealed: RelatedManager[Book, QuerySet[Book, Book]]
    reveal_type(author.books.first())  # revealed: Book | None

    # An abstract model has no reverse accessor of its own.
    author.publications  # error: [missing-attribute]
```

A relation to `"self"` adds the reverse accessor to the model itself:

```py
class Category(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.SET_NULL, related_name="children")

def _(category: Category):
    reveal_type(category.children.first())  # revealed: Category | None
```

A member that the model declares, such as a field, a method, a manager or an annotation, keeps its
type when a reverse accessor has the same name. Django's system checks reject a reverse accessor
that clashes with a field, and one that replaces another member is a mistake:

```py
class Publisher(models.Model):
    name = models.CharField(max_length=100)
    catalogue = models.Manager()
    reviews: int

    def magazine_set(self) -> str:
        return ""

class Magazine(models.Model):
    publisher = models.ForeignKey(Publisher, on_delete=models.CASCADE)
    printer = models.ForeignKey(Publisher, on_delete=models.CASCADE, related_name="name")
    reviewer = models.ForeignKey(Publisher, on_delete=models.CASCADE, related_name="reviews")
    distributor = models.ForeignKey(Publisher, on_delete=models.CASCADE, related_name="catalogue")

def _(publisher: Publisher):
    reveal_type(publisher.name)  # revealed: str
    reveal_type(publisher.reviews)  # revealed: int
    reveal_type(publisher.magazine_set())  # revealed: str
```

On a model without managers, the `objects` manager that Django adds keeps its name:

```py
class Crate(models.Model):
    pass

class Parcel(models.Model):
    crate = models.ForeignKey(Crate, on_delete=models.CASCADE, related_name="objects")

reveal_type(Crate.objects.get())  # revealed: Crate
```

## Reverse accessors across modules

A relation that is declared in another app also adds a reverse accessor. Django imports the `models`
module of each installed app, so we look for relations in every `models` module of the project:

`library/__init__.py`:

```py
```

`library/models.py`:

```py
from django.db import models

class Author(models.Model):
    pass
```

`shop/__init__.py`:

```py
```

`shop/models.py`:

```py
from django.db import models
from library.models import Author

class Order(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    reviewer = models.ForeignKey("library.Author", on_delete=models.CASCADE, related_name="reviews")

def _(author: Author):
    reveal_type(author.order_set.get())  # revealed: Order
    reveal_type(author.reviews.get())  # revealed: Order
```

A model in a module that is not a `models` module only adds reverse accessors to the models of its
own module:

`shop/drafts.py`:

```py
from django.db import models
from library.models import Author

class Draft(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)

def _(author: Author):
    author.draft_set  # error: [missing-attribute]
```

A `models` package counts too, with each of its submodules:

`billing/__init__.py`:

```py
```

`billing/models/__init__.py`:

```py
```

`billing/models/invoice.py`:

```py
from django.db import models
from library.models import Author

class Invoice(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
```

`library/views.py`:

```py
from library.models import Author

def _(author: Author):
    reveal_type(author.invoice_set.get())  # revealed: Invoice
```

## Primary key of an abstract model's subclasses

An abstract model cannot be instantiated, so a value annotated with an abstract model is always an
instance of a concrete subclass, which has a primary key. `pk` and `id` follow the primary keys of
the concrete subclasses that we find:

```py
from django.db import models

class Publication(models.Model):
    class Meta:
        abstract = True

class Book(Publication):
    pass

class Magazine(Publication):
    pass

def _(publication: Publication):
    reveal_type(publication.pk)  # revealed: int
    reveal_type(publication.id)  # revealed: int
```

`id` is only available if every concrete subclass has an automatic primary key:

```py
class Document(models.Model):
    class Meta:
        abstract = True

class Report(Document):
    pass

class Standard(Document):
    code = models.CharField(max_length=20, primary_key=True)

def _(document: Document):
    reveal_type(document.pk)  # revealed: int | str
    document.id  # error: [missing-attribute]
```

An abstract model without concrete subclasses keeps the `pk` type from the stubs:

```py
class Unused(models.Model):
    class Meta:
        abstract = True

def _(unused: Unused):
    reveal_type(unused.pk)  # revealed: Any
    unused.id  # error: [missing-attribute]
```
