# Django relations from installed apps

The apps listed in `INSTALLED_APPS` add relations to the project's models.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
    "djangorestframework==3.18.3",
    "djangorestframework-stubs==3.18.2",
]
```

## Relations from installed apps

The models of installed apps can refer to the project's models, usually to the user model through
`settings.AUTH_USER_MODEL`. Stubs declare such fields without their arguments, so we read the
relations from the source of the apps that `INSTALLED_APPS` lists.

### Apps listed in `INSTALLED_APPS`

Here, the `Token` model of Django REST framework's `authtoken` app refers to the custom user model:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
INSTALLED_APPS = [
    "django.contrib.auth",
    "django.contrib.contenttypes",
    "rest_framework.authtoken",
    "accounts",
]
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from accounts.models import Member

def _(member: Member):
    reveal_type(member.auth_token)  # revealed: Token

    # `django.contrib.admin` is not installed.
    member.logentry_set  # error: [missing-attribute]

Member.objects.order_by("auth_token__created")  # ok
```

### Models in a package

The `models` module of an installed app can be a package that imports its models from submodules:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "bookmarks"]
```

`/.venv/<path-to-site-packages>/bookmarks/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/bookmarks/models/__init__.py`:

```py
from .bookmark import Bookmark
```

`/.venv/<path-to-site-packages>/bookmarks/models/bookmark.py`:

```py
from django.conf import settings
from django.db import models

class Bookmark(models.Model):
    owner = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.CASCADE, related_name="bookmarks")
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.bookmarks.get())  # revealed: Bookmark
```

### A model of an installed app imported by the project

The module of the user model can import a model of an installed app, which makes that model one of
the models of a project `models` module too. We still read its relations from the app's source:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
INSTALLED_APPS = [
    "django.contrib.auth",
    "django.contrib.contenttypes",
    "rest_framework.authtoken",
    "accounts",
]
AUTH_USER_MODEL = "accounts.Member"
```

`accounts/__init__.py`:

```py
```

`accounts/models.py`:

```py
from django.contrib.auth.models import AbstractUser
from rest_framework.authtoken.models import Token

class Member(AbstractUser):
    pass
```

`views.py`:

```py
from accounts.models import Member

def _(member: Member):
    reveal_type(member.auth_token)  # revealed: Token
```

### Names bound to lists

`INSTALLED_APPS` can be the sum of lists that the settings module binds to names:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
DJANGO_APPS = ["django.contrib.admin", "django.contrib.auth", "django.contrib.contenttypes"]
THIRD_PARTY_APPS = ["rest_framework.authtoken"]

INSTALLED_APPS = DJANGO_APPS + THIRD_PARTY_APPS
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.auth_token)  # revealed: Token
    reveal_type(user.logentry_set.get())  # revealed: LogEntry
```

### Sums of lists

A sum of literal lists works too:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
INSTALLED_APPS = ["django.contrib.admin", "django.contrib.auth", "django.contrib.contenttypes"] + ["rest_framework.authtoken"]
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.auth_token)  # revealed: Token
    reveal_type(user.logentry_set.get())  # revealed: LogEntry
```

### Chains of names

A name can be bound to another name, or to a sum that contains names:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
BASE_APPS = ["django.contrib.admin", "django.contrib.auth", "django.contrib.contenttypes"]
APPS = BASE_APPS + ["rest_framework.authtoken"]

INSTALLED_APPS = APPS
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.auth_token)  # revealed: Token
    reveal_type(user.logentry_set.get())  # revealed: LogEntry
```

### Augmented assignments

`+=` adds apps to the list. We include the apps of every binding of `INSTALLED_APPS`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
INSTALLED_APPS = ["django.contrib.admin", "django.contrib.auth", "django.contrib.contenttypes"]
INSTALLED_APPS += ["rest_framework.authtoken"]
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.auth_token)  # revealed: Token
    reveal_type(user.logentry_set.get())  # revealed: LogEntry
```

### Star imports

The settings module can add apps to the list of a module that it star-imports:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/base.py`:

```py
INSTALLED_APPS = ["django.contrib.admin", "django.contrib.auth", "django.contrib.contenttypes"]
```

`mysite/settings.py`:

```py
from .base import *

INSTALLED_APPS += ["rest_framework.authtoken"]
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.auth_token)  # revealed: Token
    reveal_type(user.logentry_set.get())  # revealed: LogEntry
```

### `AppConfig` classes

An entry can name an `AppConfig` class instead of a package. The `name` attribute of the class names
the package of the app, and the class can inherit it, as `AdminConfig` does from
`SimpleAdminConfig`:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
INSTALLED_APPS = [
    "django.contrib.admin.apps.AdminConfig",
    "django.contrib.auth",
    "django.contrib.contenttypes",
    "rest_framework.authtoken.apps.AuthTokenConfig",
]
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.auth_token)  # revealed: Token
    reveal_type(user.logentry_set.get())  # revealed: LogEntry
```

### `INSTALLED_APPS` that we cannot read

When a binding of `INSTALLED_APPS` is not a list of string literals that we can read, we do not know
the installed apps, and do not read the relations of any of them:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
def get_apps() -> list[str]:
    return ["rest_framework.authtoken"]

INSTALLED_APPS = ["django.contrib.admin", "django.contrib.auth", "django.contrib.contenttypes"]
INSTALLED_APPS += get_apps()
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    user.auth_token  # error: [missing-attribute]
    user.logentry_set  # error: [missing-attribute]
```

### `INSTALLED_APPS` set under a condition

A binding of `INSTALLED_APPS` that only runs under a condition counts like any other. An extra app
can only add relations, so we read the apps of every binding, even when the setting might not be
set:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`mysite/settings.py`:

```py
import os

if os.environ.get("WITH_TOKENS") is not None:
    INSTALLED_APPS = ["django.contrib.auth", "django.contrib.contenttypes", "rest_framework.authtoken"]
```

`views.py`:

```py
from django.contrib.auth.models import User

def _(user: User):
    reveal_type(user.auth_token)  # revealed: Token
```
