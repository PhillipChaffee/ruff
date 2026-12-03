# Django many-to-many fields

A `ManyToManyField` relates two models through an intermediate table.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Many-to-many fields

A `ManyToManyField` gives each instance a manager for the related model. The `through` attribute of
the field is the model of the intermediate table, which Django creates when none is given:

```py
from django.db import models

class Tag(models.Model):
    pass

class Book(models.Model):
    tags = models.ManyToManyField(Tag)

def _(book: Book):
    reveal_type(book.tags)  # revealed: ManyRelatedManager[Tag, Book_tags]
    reveal_type(book.tags.all())  # revealed: QuerySet[Tag, Tag]

reveal_type(Book.tags.through)  # revealed: type[Book_tags]
```

The automatically created model has a foreign key to each of the two models:

```py
def _(book: Book):
    tagging = book.tags.through.objects.get()
    reveal_type(tagging.book)  # revealed: Book
    reveal_type(tagging.tag)  # revealed: Tag
    reveal_type(tagging.tag_id)  # revealed: int
    reveal_type(tagging.pk)  # revealed: int
```

For a relation from a model to itself, the foreign keys are named `from_<model>` and `to_<model>`:

```py
class Person(models.Model):
    friends = models.ManyToManyField("self")

def _(person: Person):
    friendship = person.friends.through.objects.get()
    reveal_type(friendship.from_person)  # revealed: Person
    reveal_type(friendship.to_person)  # revealed: Person
```

The related model and the model of the intermediate table can be given as a class or as the name of
a model in the same module:

```py
class Author(models.Model):
    books = models.ManyToManyField("Novel", through="Authorship")

class Novel(models.Model):
    pass

class Authorship(models.Model):
    author = models.ForeignKey(Author, on_delete=models.CASCADE)
    novel = models.ForeignKey(Novel, on_delete=models.CASCADE)

def _(author: Author):
    reveal_type(author.books)  # revealed: ManyRelatedManager[Novel, Authorship]
    reveal_type(author.books.first())  # revealed: Novel | None

reveal_type(Author.books.through)  # revealed: type[Authorship]
```

A subclass of `ManyToManyField` behaves the same way, and also cannot be assigned in the
constructor:

```py
class TagField(models.ManyToManyField):  # error: [missing-type-argument]
    pass

class Magazine(models.Model):
    tags = TagField("Tag")

def _(magazine: Magazine):
    reveal_type(magazine.tags)  # revealed: ManyRelatedManager[Tag, Magazine_tags]

reveal_type(Magazine.tags.through)  # revealed: type[Magazine_tags]

Magazine(tags=[])  # error: [unknown-argument]
```

The manager has the methods of the related model's default manager:

```py
class GenreQuerySet(models.QuerySet["Genre"]):
    def popular(self) -> "GenreQuerySet":
        return self.filter(pk__lt=10)

class Genre(models.Model):
    objects = GenreQuerySet.as_manager()

class Film(models.Model):
    genres = models.ManyToManyField(Genre)

def _(film: Film):
    reveal_type(film.genres.popular())  # revealed: GenreQuerySet
    reveal_type(film.genres.first())  # revealed: Genre | None
```

`create()` of the manager takes the keywords of the related model's constructor, and the
`through_defaults` of the intermediate model:

```py
class Label(models.Model):
    name = models.CharField(max_length=20)

class Album(models.Model):
    labels = models.ManyToManyField(Label)

def _(album: Album):
    reveal_type(album.labels.create(name="Indie", through_defaults={}))  # revealed: Label
    album.labels.create(nme="Indie")  # error: [unknown-argument]
```

The related model gets a manager for the models that refer to it, with the same intermediate model.
Its name is the `related_name`, or the lowercase name of the source model followed by `_set`:

```py
class Shelf(models.Model):
    pass

class Volume(models.Model):
    shelves = models.ManyToManyField(Shelf, related_name="volumes")
    archives = models.ManyToManyField(Shelf, related_name="+")

def _(shelf: Shelf, tag: Tag, novel: Novel):
    reveal_type(shelf.volumes)  # revealed: ManyRelatedManager[Volume, Volume_shelves]
    reveal_type(shelf.volumes.first())  # revealed: Volume | None
    reveal_type(tag.book_set)  # revealed: ManyRelatedManager[Book, Book_tags]
    reveal_type(novel.author_set)  # revealed: ManyRelatedManager[Author, Authorship]
```

A `related_name` that ends with `+` hides the relation, and a symmetrical relation from a model to
itself has no reverse accessor:

```py
def _(shelf: Shelf, person: Person):
    shelf.volume_set  # error: [missing-attribute]
    person.person_set  # error: [missing-attribute]
```

With `symmetrical=False`, a relation from a model to itself goes one way, and the model gets a
reverse accessor for the other way:

```py
class Reader(models.Model):
    follows = models.ManyToManyField("self", symmetrical=False)

def _(reader: Reader):
    reveal_type(reader.follows)  # revealed: ManyRelatedManager[Reader, Reader_follows]
    reveal_type(reader.reader_set)  # revealed: ManyRelatedManager[Reader, Reader_follows]
```

When we cannot resolve the model of the intermediate table, its type is unknown:

```py
class Course(models.Model):
    tags = models.ManyToManyField(Tag, through="Enrollment")

def _(course: Course, tag: Tag):
    reveal_type(course.tags)  # revealed: ManyRelatedManager[Tag, Any]
    reveal_type(tag.course_set)  # revealed: ManyRelatedManager[Course, Unknown]
```
