# Django foreign key targets

A relation field names its target model with a class, or with a string that Django resolves when the
app registry is ready. django-stubs infers the target only from a class, and only for a field class
with type parameters. We resolve the other targets ourselves.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = ["django-stubs==6.1.3"]
```

## Target named by a string

The target can be given as the name of a model in the same module, or as `"self"` for the model that
declares the field:

```py
from django.db import models

class Author(models.Model):
    mentor = models.ForeignKey("self", null=True, on_delete=models.SET_NULL)

class Book(models.Model):
    author = models.ForeignKey("Author", on_delete=models.CASCADE)
    editor = models.ForeignKey("Author", null=True, on_delete=models.SET_NULL)
    cover = models.OneToOneField("Cover", null=True, on_delete=models.SET_NULL)

class Cover(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

def _(book: Book, author: Author):
    reveal_type(book.author)  # revealed: Author
    reveal_type(book.editor)  # revealed: Author | None
    reveal_type(author.mentor)  # revealed: Author | None
    reveal_type(book.cover)  # revealed: Cover | None

    book.author = None  # error: [invalid-assignment]
    book.editor = None  # ok
```

The type of `<field>_id` follows the primary key of the target:

```py
def _(book: Book):
    reveal_type(book.author_id)  # revealed: int
    reveal_type(book.editor_id)  # revealed: int | None
    reveal_type(book.cover_id)  # revealed: str | None
```

## Target in another app

A reference of the form `"<app label>.<model>"` names a model of another app. The label is by
default the name of the app's package, and we look for the model in the `models` module of a package
with that name:

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.db import models

class Author(models.Model):
    name = models.CharField(max_length=100)

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)
```

`reviews/__init__.py`:

```py
# empty
```

`reviews/models.py`:

```py
from django.db import models

class Review(models.Model):
    book = models.ForeignKey("library.Book", on_delete=models.CASCADE)
    editor = models.ForeignKey("library.Author", null=True, on_delete=models.SET_NULL)
    readers = models.ManyToManyField("library.Author")

def _(review: Review):
    reveal_type(review.book)  # revealed: Book
    reveal_type(review.book_id)  # revealed: str
    reveal_type(review.editor)  # revealed: Author | None
    reveal_type(review.readers.get())  # revealed: Author
```

## Target that does not resolve

A reference to an app that we cannot find, to a name that does not exist, or to something that is
not a model keeps the type that django-stubs gives it:

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
class Shelf:
    pass
```

`reviews/__init__.py`:

```py
# empty
```

`reviews/models.py`:

```py
from django.db import models

class Note:
    pass

class Review(models.Model):
    book = models.ForeignKey("unknown_app.Book", on_delete=models.CASCADE)
    editor = models.ForeignKey("unknown_app.Author", null=True, on_delete=models.SET_NULL)
    missing = models.ForeignKey("Missing", on_delete=models.CASCADE)
    note = models.ForeignKey("Note", on_delete=models.CASCADE)
    shelf = models.ForeignKey("library.Shelf", on_delete=models.CASCADE)

def _(review: Review):
    reveal_type(review.book)  # revealed: Any
    reveal_type(review.editor)  # revealed: Any
    reveal_type(review.missing)  # revealed: Any
    reveal_type(review.note)  # revealed: Any
    reveal_type(review.shelf)  # revealed: Any
```

## Target that is not a string literal

A target that is neither a class nor a string literal, such as the `AUTH_USER_MODEL` setting, keeps
the type that django-stubs gives it when we do not know the user model. Here the project has no
settings module that we can find (see `django_user_model.md`):

```py
from django.conf import settings
from django.db import models

class Post(models.Model):
    author = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE)

def _(post: Post):
    reveal_type(post.author)  # revealed: Any
```

## Target named by a string, without a reverse accessor

Setting `related_name="+"` disables only the reverse accessor on the target. The field itself still
refers to the target:

```py
from django.db import models

class Author(models.Model):
    pass

class Book(models.Model):
    author = models.ForeignKey("Author", on_delete=models.CASCADE, related_name="+")

def _(book: Book):
    reveal_type(book.author)  # revealed: Author
```

## Field class without type parameters

django-stubs infers the target from the type parameters of the field class. A subclass of
`ForeignKey` that does not declare them gets its target from its first argument, whether that is a
class or a string:

```py
from django.db import models

class PlainForeignKey(models.ForeignKey):
    pass

class Book(models.Model):
    pass

class Page(models.Model):
    book = PlainForeignKey(Book, on_delete=models.CASCADE)
    previous = PlainForeignKey("self", null=True, on_delete=models.SET_NULL)

def _(page: Page):
    reveal_type(page.book)  # revealed: Book
    reveal_type(page.book_id)  # revealed: int
    reveal_type(page.previous)  # revealed: Page | None

    page.book = None  # error: [invalid-assignment]
```

## Field class with type arguments

We resolve only the targets that django-stubs cannot infer. A subclass of `ForeignKey` that declares
its type arguments keeps them:

```py
from django.db import models

class Book(models.Model):
    pass

class OptionalBookKey(models.ForeignKey[Book | None, Book | None]):
    pass

class Page(models.Model):
    book = OptionalBookKey(Book, on_delete=models.CASCADE)

def _(page: Page):
    reveal_type(page.book)  # revealed: Book | None
```

## Primary key that is a relation named by a string

When a relation is the primary key, `pk` has the type of the target's primary key:

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

class Ebook(models.Model):
    book = models.OneToOneField("Book", on_delete=models.CASCADE, primary_key=True)

def _(ebook: Ebook):
    reveal_type(ebook.book)  # revealed: Book
    reveal_type(ebook.pk)  # revealed: str
```

A model that inherits from a concrete model shares its primary key. The field stays on the model
that declares it, so its target is still resolved in `library`:

`shop/__init__.py`:

```py
# empty
```

`shop/models.py`:

```py
from library.models import Ebook

class Download(Ebook):
    pass

def _(download: Download):
    reveal_type(download.pk)  # revealed: str
```

## `"self"` on an abstract base

Django creates a field of an abstract model on each concrete model that inherits it, and resolves
the target for that model. Here, `"self"` refers to `Category`:

```py
from django.db import models

class Node(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

    class Meta:
        abstract = True

class Category(Node):
    pass

def _(category: Category):
    reveal_type(category.parent)  # revealed: Category | None
    reveal_type(category.parent_id)  # revealed: int | None
```

On the abstract model itself, the target depends on the model that inherits the field, so the field
keeps the type that django-stubs gives it:

```py
def _(node: Node):
    reveal_type(node.parent)  # revealed: Any
```

## `"self"` on a concrete base

A model that inherits from a concrete model does not get its own copy of the base's fields. Here,
`"self"` refers to `Place`, the model that declares the field:

```py
from django.db import models

class Place(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

class Restaurant(Place):
    pass

def _(restaurant: Restaurant):
    reveal_type(restaurant.parent)  # revealed: Place | None
```

## `"self"` on an abstract base of a concrete base

Django copies the fields of an abstract model only into the models that list it as a base, directly
or through other abstract models. A proxy model of `Category` has no copy of its own, so `"self"`
still refers to `Category`:

```py
from django.db import models

class Node(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

    class Meta:
        abstract = True

class Category(Node):
    pass

class ActiveCategory(Category):
    class Meta:
        proxy = True

def _(active: ActiveCategory, category: Category):
    reveal_type(active.parent)  # revealed: Category | None
    reveal_type(active.parent_id)  # revealed: int | None
    active.parent = category  # ok
```

The same holds for a model that inherits from `Category`:

```py
class Subcategory(Category):
    pass

def _(subcategory: Subcategory, category: Category):
    reveal_type(subcategory.parent)  # revealed: Category | None
    subcategory.parent = category  # ok
```

It also holds when the model lists an abstract subclass of `Node` as another base, because the copy
of `Category` already exists:

```py
class Tree(Node):
    class Meta:
        abstract = True

class Leaf(Subcategory, Tree):
    pass

def _(leaf: Leaf):
    reveal_type(leaf.parent)  # revealed: Category | None
```

## `"self"` on an abstract base next to a concrete base

A model that lists both a concrete model and an abstract model as bases gets a copy of the fields of
the abstract model:

```py
from django.db import models

class Node(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

    class Meta:
        abstract = True

class Place(models.Model):
    pass

class Restaurant(Place, Node):
    pass

def _(restaurant: Restaurant):
    reveal_type(restaurant.parent)  # revealed: Restaurant | None
```

Django does not copy a field if the concrete model has a field of the same name, or if a class
before the abstract model in the MRO has an attribute of that name:

```py
class Venue(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

class Theater(Venue, Node):
    pass

class Titled:
    parent = "none"

class Cinema(Titled, Node):
    pass

def _(theater: Theater, cinema: Cinema):
    reveal_type(theater.parent)  # revealed: Venue | None
    reveal_type(cinema.parent)  # revealed: str
```

## Bare name on an abstract base in another app

A bare model name in a field of an abstract model refers to a model of the app that the concrete
model belongs to, not of the app that defines the abstract model. Here, `"Author"` names the
`Author` model of `library`:

`base/__init__.py`:

```py
# empty
```

`base/models.py`:

```py
from django.db import models

class Publication(models.Model):
    author = models.ForeignKey("Author", on_delete=models.CASCADE)

    class Meta:
        abstract = True
```

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.db import models

from base.models import Publication

class Author(models.Model):
    pass

class Book(Publication):
    pass

def _(book: Book):
    reveal_type(book.author)  # revealed: Author
    reveal_type(book.author_id)  # revealed: int
```

## Primary key on an abstract base of a concrete base

A model that inherits from a concrete model shares its primary key also when the concrete model
copies the primary key from an abstract base. The target is resolved for the concrete model, in
`library`:

`library/__init__.py`:

```py
# empty
```

`library/models.py`:

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

class Edition(models.Model):
    book = models.OneToOneField("Book", on_delete=models.CASCADE, primary_key=True)

    class Meta:
        abstract = True

class Paperback(Edition):
    pass

def _(paperback: Paperback):
    reveal_type(paperback.pk)  # revealed: str
```

`shop/__init__.py`:

```py
# empty
```

`shop/models.py`:

```py
from library.models import Paperback

class Sale(Paperback):
    pass

def _(sale: Sale):
    reveal_type(sale.pk)  # revealed: str
```

## `"self"` on an abstract base of an abstract base

An abstract model copies the fields of its own abstract bases, and passes them on to the models that
inherit from it:

```py
from django.db import models

class Node(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

    class Meta:
        abstract = True

class Tree(Node):
    class Meta:
        abstract = True

class Forest(Tree):
    pass

def _(forest: Forest):
    reveal_type(forest.parent)  # revealed: Forest | None
```

## Field of an abstract base that a model replaces

Django does not copy a field of an abstract base into a model that has its own field of that name:

```py
from django.db import models

class Node(models.Model):
    parent = models.ForeignKey("self", null=True, on_delete=models.CASCADE)

    class Meta:
        abstract = True

class Tag(models.Model):
    code = models.CharField(max_length=10, primary_key=True)

class Topic(Node):
    parent = models.ForeignKey("Tag", null=True, on_delete=models.CASCADE)

def _(topic: Topic):
    reveal_type(topic.parent)  # revealed: Tag | None
    reveal_type(topic.parent_id)  # revealed: str | None
```

This includes a field that the `name` argument renames:

```py
class Label(Node):
    link = models.ForeignKey("Tag", name="parent", null=True, on_delete=models.CASCADE)

def _(label: Label):
    reveal_type(label.parent_id)  # revealed: str | None
```

An abstract model can remove a field of its abstract base by setting the attribute to `None`. The
models that inherit from it then have no such field:

```py
class Leaf(Node):
    parent = None

    class Meta:
        abstract = True

class Page(Leaf):
    pass

def _(page: Page):
    reveal_type(page.parent)  # revealed: None | Unknown
```

## Annotated ID of a foreign key from an abstract base

An explicit annotation of `<field>_id` determines its type for both reads and writes, also when the
model copies the foreign key from an abstract base. The annotation can be on the abstract base:

```py
from django.db import models

class Place(models.Model):
    pass

class Owned(models.Model):
    owner = models.ForeignKey("Place", on_delete=models.CASCADE)
    owner_id: int

    class Meta:
        abstract = True

class Shop(Owned):
    pass

def _(shop: Shop):
    reveal_type(shop.owner_id)  # revealed: int
    shop.owner_id = "1"  # error: [invalid-assignment]
```

It can also be on another base class of the model. Without an annotation, the ID accepts every value
that the primary key of `Place` accepts:

```py
class Rented(models.Model):
    tenant = models.ForeignKey("Place", on_delete=models.CASCADE)

    class Meta:
        abstract = True

class StallAnnotations:
    tenant_id: int

class Stall(StallAnnotations, Rented):
    pass

class Kiosk(Rented):
    pass

def _(stall: Stall, kiosk: Kiosk):
    reveal_type(stall.tenant_id)  # revealed: int
    stall.tenant_id = "1"  # error: [invalid-assignment]
    kiosk.tenant_id = "1"  # ok
```

The constructor still takes the field and its ID as keywords:

```py
Stall(tenant=Place(), tenant_id=1)  # ok
```
