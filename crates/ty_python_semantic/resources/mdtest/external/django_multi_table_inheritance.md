# Django multi-table inheritance

A model that inherits from a concrete model gets its own table, linked to the parent's.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Multi-table inheritance

### Parent link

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

### Custom primary key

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

### Multiple parents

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

### Abstract parents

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

### Proxy models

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

A foreign key to a proxy model returns the proxy model, but accepts any instance of the concrete
model, because Django only checks the concrete model:

```py
class Reader(models.Model):
    favourite = models.ForeignKey(BookProxy, on_delete=models.CASCADE)
    wish = models.ForeignKey("BookProxy", null=True, on_delete=models.SET_NULL, related_name="wishers")

def _(reader: Reader, book: Book):
    reveal_type(reader.favourite)  # revealed: BookProxy
    reveal_type(reader.wish)  # revealed: BookProxy | None

    reader.favourite = book  # ok
    reader.wish = book  # ok
    Reader(favourite=book, wish=book)  # ok
```

Django adds the reverse accessor of such a relation to the concrete model, and the proxy model
inherits it:

```py
def _(book: Book, proxy: BookProxy):
    reveal_type(book.wishers.get())  # revealed: Reader
    reveal_type(proxy.wishers.get())  # revealed: Reader
```

This also holds for a relation to a proxy of a proxy model, and for a many-to-many field:

```py
class BookProxyProxy(BookProxy):
    class Meta:
        proxy = True

class Collector(models.Model):
    pick = models.ForeignKey(BookProxyProxy, on_delete=models.CASCADE, related_name="pickers")
    shelf = models.ManyToManyField(BookProxy, related_name="shelvers")

def _(book: Book, proxy: BookProxy, proxy_proxy: BookProxyProxy):
    reveal_type(book.pickers.get())  # revealed: Collector
    reveal_type(proxy_proxy.pickers.get())  # revealed: Collector
    reveal_type(book.shelvers.get())  # revealed: Collector
    reveal_type(proxy.shelvers.get())  # revealed: Collector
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

### Explicit parent link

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

### Child accessor

The parent model has a reverse accessor named after the child model:

```py
from django.db import models

class Book(models.Model):
    pass

class Ebook(Book):
    pass

def _(book: Book):
    reveal_type(book.ebook)  # revealed: Ebook
```

A proxy model uses the table of its parent, so the parent has no accessor for it:

```py
class BookProxy(Book):
    class Meta:
        proxy = True

def _(book: Book):
    book.bookproxy  # error: [missing-attribute]
```

A relation to a child model adds the reverse accessor to the child, which has its own table, and not
to the parent:

```py
class Buyer(models.Model):
    ebook = models.ForeignKey(Ebook, on_delete=models.CASCADE, related_name="buyers")

def _(book: Book, ebook: Ebook):
    reveal_type(ebook.buyers.get())  # revealed: Buyer
    book.buyers  # error: [missing-attribute]
```
