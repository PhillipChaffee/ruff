# Django settings

`django.conf.settings` exposes Django's own settings and those of the project.

```toml
[environment]
python-version = "3.13"
python-platform = "linux"

[project]
dependencies = [
    "django-stubs @ git+https://github.com/typeddjango/django-stubs.git@dac9aee90311d77bd8bbc55d18e403479adece83",
]
```

## Settings

`django.conf.settings` gives access to the settings of the project. Django's own settings have the
types of their defaults in `django.conf.global_settings`:

```py
from django.conf import settings

reveal_type(settings.DEBUG)  # revealed: bool
reveal_type(settings.INSTALLED_APPS)  # revealed: list[str]
```

Without a settings module that we can find (see below), any other setting has the type `Any`:

```py
reveal_type(settings.PAYMENT_PROVIDER)  # revealed: Any
settings.NOT_A_SETTING  # ok
```

## Project settings

Django reads the settings module that the `DJANGO_SETTINGS_MODULE` environment variable names. We
use the default that the project's `manage.py` sets. We read the settings module without running it:

`manage.py`:

```py
import os
import sys

def main() -> None:
    os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
    from django.core.management import execute_from_command_line

    execute_from_command_line(sys.argv)
```

`mysite/__init__.py`:

```py
```

`mysite/base.py`:

```py
PAYMENT_PROVIDER = "stripe"
DEBUG = False
```

`mysite/settings.py`:

```py
from .base import *

DEBUG = True
RETRY_LIMIT = 3
```

Settings have the types of their values in the settings module, or else of Django's defaults. Django
raises `AttributeError` for a setting that is defined in neither:

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: int
reveal_type(settings.PAYMENT_PROVIDER)  # revealed: str
reveal_type(settings.DEBUG)  # revealed: bool
reveal_type(settings.INSTALLED_APPS)  # revealed: list[str]

settings.NOT_A_SETTING  # error: [invalid-attribute-access]
```

## Settings that we cannot fully see

A settings module can define settings that we cannot see, for example through a star import of a
module that we cannot find. We do not report unknown settings then:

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
try:
    from .local import *  # error: [import-not-found]
except ImportError:
    pass

RETRY_LIMIT = 3
```

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: int
reveal_type(settings.NOT_A_SETTING)  # revealed: Any
```

## Settings defined at runtime

A settings module can also define settings in ways that we cannot follow. We do not report unknown
settings then.

### Through a module `__getattr__`

A module-level `__getattr__` function can return any setting:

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
def __getattr__(name: str) -> int:
    return 0

RETRY_LIMIT = 3
```

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: int
reveal_type(settings.NOT_A_SETTING)  # revealed: Any
```

### Through `split_settings`

`django-split-settings` executes other files in the namespace of the settings module:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`split_settings/__init__.py`:

```py
```

`split_settings/tools.py`:

```py
def include(*files: str) -> None: ...
```

`mysite/settings.py`:

```py
from split_settings.tools import include

include("components/base.py")
RETRY_LIMIT = 3
```

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: int
reveal_type(settings.NOT_A_SETTING)  # revealed: Any
```

### Through `setattr`

`setattr()` on the settings module defines a setting by name:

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
import sys

setattr(sys.modules[__name__], "RETRY_LIMIT", 3)
```

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: Any
```

### Through an alias of `globals`

Calling `globals` under another name also defines settings:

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
g = globals
g()["RETRY_LIMIT"] = 3
```

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: Any
```

### Through `builtins.globals()`

So does calling `globals` through the `builtins` module:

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
import builtins

builtins.globals()["RETRY_LIMIT"] = 3
```

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: Any
```

### A module whose name only starts with `split_settings`

We stay silent for the `split_settings` package, which includes other files at runtime, but not for
another module whose name happens to start the same way:

`manage.py`:

```py
import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "mysite.settings")
```

`mysite/__init__.py`:

```py
```

`split_settings_helpers.py`:

```py
```

`mysite/settings.py`:

```py
import split_settings_helpers

RETRY_LIMIT = 3
```

`app.py`:

```py
from django.conf import settings

reveal_type(settings.RETRY_LIMIT)  # revealed: int
settings.NOT_A_SETTING  # error: [invalid-attribute-access]
```
