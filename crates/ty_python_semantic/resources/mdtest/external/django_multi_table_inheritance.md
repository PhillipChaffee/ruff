# Django multi-table inheritance

A model that inherits from a concrete model gets its own table, linked to the parent's.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs==6.1.3",
]
```

## Parent link

A model that inherits from a concrete model gets its own database table. Django adds a
`<parent>_ptr` field to the child, a `OneToOneField` that links to the parent model, where
`<parent>` is the lowercase name of the parent model. The `<parent>_ptr_id` attribute contains the
parent's primary-key value.

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class AudioBook(Book):
    minutes = models.IntegerField()

def _(book: Book, audio_book: AudioBook):
    reveal_type(audio_book.book_ptr)  # revealed: Book
    reveal_type(audio_book.book_ptr_id)  # revealed: int

    # The parent model has no link to itself, and the name must match the parent model.
    book.book_ptr  # error: [missing-attribute]
    audio_book.author_ptr  # error: [missing-attribute]
    audio_book.audio_book_ptr  # error: [missing-attribute]
```

The ID accepts what an assignment to the parent's primary key accepts. A child that has not been
saved has no link yet, so both attributes also accept `None`. When Django saves the child, it saves
the parent's row first and sets the link to it.

```py
def _(book: Book, audio_book: AudioBook):
    audio_book.book_ptr = book
    audio_book.book_ptr_id = book.pk
    audio_book.book_ptr_id = "1"
    audio_book.book_ptr = None
    audio_book.book_ptr_id = None

    audio_book.book_ptr = "Dune"  # error: [invalid-assignment]
    audio_book.book_ptr_id = b"invalid"  # error: [invalid-assignment]
```

A model inherits the parent links of its parent.

```py
class AbridgedAudioBook(AudioBook):
    pass

def _(abridged: AbridgedAudioBook):
    reveal_type(abridged.audiobook_ptr)  # revealed: AudioBook
    reveal_type(abridged.audiobook_ptr_id)  # revealed: int
    reveal_type(abridged.book_ptr)  # revealed: Book
    reveal_type(abridged.book_ptr_id)  # revealed: int
```

## Custom primary key

The type of `<parent>_ptr_id` follows the parent model's primary key.

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

class Ebook(Book):
    pass

def _(ebook: Ebook):
    reveal_type(ebook.book_ptr)  # revealed: Book
    reveal_type(ebook.book_ptr_id)  # revealed: str
```

## Multiple parents

A model with several concrete parents has a parent link for each of them.

```py
from django.db import models

class Book(models.Model):
    isbn = models.CharField(max_length=13, primary_key=True)

class Product(models.Model):
    price = models.IntegerField()

class BookProduct(Product, Book):
    pass

def _(book_product: BookProduct):
    reveal_type(book_product.product_ptr)  # revealed: Product
    reveal_type(book_product.product_ptr_id)  # revealed: int
    reveal_type(book_product.book_ptr)  # revealed: Book
    reveal_type(book_product.book_ptr_id)  # revealed: str
```

## Abstract parents

An abstract model has no database table, so Django does not add a parent link for it.

```py
from django.db import models

class AbstractBook(models.Model):
    title = models.CharField(max_length=200)

    class Meta:
        abstract = True

class Book(AbstractBook):
    pass

def _(book: Book):
    book.abstractbook_ptr  # error: [missing-attribute]
```

An abstract model that inherits from a concrete model passes the parent link on to its children.

```py
class AbstractEbook(Book):
    class Meta:
        abstract = True

class Ebook(AbstractEbook):
    pass

def _(ebook: Ebook):
    reveal_type(ebook.book_ptr)  # revealed: Book
    reveal_type(ebook.book_ptr_id)  # revealed: int
    ebook.abstractebook_ptr  # error: [missing-attribute]
```

Django adds the parent link to the abstract model itself, so the abstract model's methods can use
it:

```py
class AbstractAudioBook(Book):
    class Meta:
        abstract = True

    def parent(self) -> Book:
        return self.book_ptr  # ok
```

## Proxy models

A proxy model uses the database table of its parent, so Django does not add a parent link for it.

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class BookProxy(Book):
    class Meta:
        proxy = True

def _(proxy: BookProxy):
    proxy.book_ptr  # error: [missing-attribute]
    proxy.book_ptr_id  # error: [missing-attribute]
```

A concrete child of a proxy model links to the proxy's concrete parent.

```py
class Ebook(BookProxy):
    pass

def _(ebook: Ebook):
    reveal_type(ebook.book_ptr)  # revealed: Book
    ebook.bookproxy_ptr  # error: [missing-attribute]
```

A proxy model inherits the parent links of its parent.

```py
class EbookProxy(Ebook):
    class Meta:
        proxy = True

def _(proxy: EbookProxy):
    reveal_type(proxy.book_ptr)  # revealed: Book
    proxy.ebook_ptr  # error: [missing-attribute]
```

Configuration inherited from an ordinary class retains its `proxy` setting.

```py
class Options:
    proxy = True

class InheritedProxy(Book):
    class Meta(Options):
        pass

def _(proxy: InheritedProxy):
    proxy.book_ptr  # error: [missing-attribute]
```

## Explicit parent link

A `OneToOneField` declared with `parent_link=True` replaces the automatic `<parent>_ptr` field.

```py
from django.db import models

class Book(models.Model):
    title = models.CharField(max_length=200)

class Ebook(Book):
    book = models.OneToOneField(Book, on_delete=models.CASCADE, parent_link=True, primary_key=True)

def _(ebook: Ebook):
    reveal_type(ebook.book)  # revealed: Book
    reveal_type(ebook.book_id)  # revealed: int
    ebook.book_ptr  # error: [missing-attribute]
    ebook.book_ptr_id  # error: [missing-attribute]

    # The child keeps the parent's automatic primary key, `id`.
    reveal_type(ebook.id)  # revealed: int
```

Children inherit the explicit parent link instead of an automatic one.

```py
class PdfEbook(Ebook):
    pass

def _(pdf_ebook: PdfEbook):
    reveal_type(pdf_ebook.ebook_ptr)  # revealed: Ebook
    reveal_type(pdf_ebook.book)  # revealed: Book
    pdf_ebook.book_ptr  # error: [missing-attribute]
```

An explicit parent link only replaces the automatic field for the model that it relates to.

```py
class SignedPdfEbook(PdfEbook):
    pdf = models.OneToOneField(PdfEbook, on_delete=models.CASCADE, parent_link=True, primary_key=True)

def _(signed: SignedPdfEbook):
    reveal_type(signed.pdf)  # revealed: PdfEbook
    reveal_type(signed.ebook_ptr)  # revealed: Ebook
    signed.pdfebook_ptr  # error: [missing-attribute]
```

A model with several concrete parents keeps the automatic parent links to the other parents.

```py
class Product(models.Model):
    price = models.IntegerField()

class BookProduct(Product, Book):
    book = models.OneToOneField(Book, on_delete=models.CASCADE, parent_link=True)

def _(book_product: BookProduct):
    reveal_type(book_product.book)  # revealed: Book
    book_product.book_ptr  # error: [missing-attribute]
    reveal_type(book_product.product_ptr)  # revealed: Product
```

An abstract model can declare the parent link, which Django copies into each child. The abstract
model can inherit from the parent:

```py
class AbstractAudioBook(Book):
    book = models.OneToOneField(Book, on_delete=models.CASCADE, parent_link=True, primary_key=True)

    class Meta:
        abstract = True

class AudioBook(AbstractAudioBook):
    pass

def _(audio_book: AudioBook):
    reveal_type(audio_book.book)  # revealed: Book
    audio_book.book_ptr  # error: [missing-attribute]
```

Or the child can list the abstract model next to the parent:

```py
class BookLink(models.Model):
    book = models.OneToOneField(Book, on_delete=models.CASCADE, parent_link=True, primary_key=True)

    class Meta:
        abstract = True

class Magazine(Book, BookLink):
    pass

def _(magazine: Magazine):
    reveal_type(magazine.book)  # revealed: Book
    magazine.book_ptr  # error: [missing-attribute]
```

A relation to the parent that is not declared with `parent_link=True`, such as a `ForeignKey` or
another `OneToOneField`, leaves the automatic link in place:

```py
class Translation(Book):
    original = models.ForeignKey(Book, on_delete=models.CASCADE, related_name="translations")

class Sequel(Book):
    prequel = models.OneToOneField(Book, on_delete=models.CASCADE, related_name="next_book")

def _(translation: Translation, sequel: Sequel):
    reveal_type(translation.original)  # revealed: Book
    reveal_type(translation.book_ptr)  # revealed: Book
    reveal_type(sequel.prequel)  # revealed: Book
    reveal_type(sequel.book_ptr)  # revealed: Book
```

Django uses only a `OneToOneField` as a parent link, so a `ForeignKey` declared with
`parent_link=True` also leaves the automatic link in place:

```py
class Excerpt(Book):
    source = models.ForeignKey(Book, on_delete=models.CASCADE, parent_link=True, related_name="excerpts")

def _(excerpt: Excerpt):
    reveal_type(excerpt.source)  # revealed: Book
    reveal_type(excerpt.book_ptr)  # revealed: Book
```

## Annotated parent link

An explicit annotation of `<parent>_ptr` or `<parent>_ptr_id` on a base class of the model
determines the type of the attribute for both reads and writes:

```py
from django.db import models

class Place(models.Model):
    pass

class RestaurantAnnotations:
    place_ptr: Place
    place_ptr_id: int

class Restaurant(RestaurantAnnotations, Place):
    pass

def _(restaurant: Restaurant):
    reveal_type(restaurant.place_ptr)  # revealed: Place
    reveal_type(restaurant.place_ptr_id)  # revealed: int
    restaurant.place_ptr = None  # error: [invalid-assignment]
    restaurant.place_ptr_id = "1"  # error: [invalid-assignment]
```

A child of that model inherits the annotated attributes. Its own parent link is still automatic:

```py
class Diner(Restaurant):
    pass

def _(diner: Diner):
    diner.place_ptr_id = "1"  # error: [invalid-assignment]
    reveal_type(diner.restaurant_ptr)  # revealed: Restaurant
```

The constructor still takes both keywords:

```py
Restaurant(place_ptr=Place(), place_ptr_id=1)  # ok
```

## Django's own abstract models

Django's `AbstractUser` is an abstract model, so a custom user model that inherits from it has no
parent link. django-stubs declares the `Meta.abstract` option of `AbstractUser` without a value. A
model that inherits from Django's concrete `User` model links to it.

```py
from django.contrib.auth.models import AbstractUser, User

class Member(AbstractUser):
    pass

class Staff(User):
    pass

def _(member: Member, staff: Staff):
    member.abstractuser_ptr  # error: [missing-attribute]
    reveal_type(staff.user_ptr)  # revealed: User
```

In a project's model, an annotation of `Meta.abstract` without a value does not make the model
abstract, so its children link to it:

```py
from django.db import models

class Book(models.Model):
    class Meta:
        abstract: bool

class Ebook(Book):
    pass

def _(ebook: Ebook):
    reveal_type(ebook.book_ptr)  # revealed: Book
```

## Primary key in an abstract model's method

Django adds no primary key to an abstract model, and each concrete subclass can declare its own, so
`self.pk` in a method of an abstract model keeps the type that the stubs declare for `Model.pk`:

```py
from django.db import models

class Labeled(models.Model):
    class Meta:
        abstract = True

    def label(self) -> str:
        reveal_type(self.pk)  # revealed: Any
        return f"#{self.pk}"
```
