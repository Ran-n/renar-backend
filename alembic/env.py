#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 10:19:09.196421
Revised: 2026/12/23 15:00:39.798143
"""

import importlib.util
from logging.config import fileConfig
from pathlib import Path

from alembic import context
from sqlalchemy import engine_from_config, pool

from renar_backend import badge_models, models  # noqa: F401  (registers all tables on Base.metadata)
from renar_backend.config import settings
from renar_backend.database import Base

config = context.config
# "%" is configparser's interpolation character: a URL-encoded option
# (e.g. options=-csearch_path%3Dschema) must have it doubled to survive.
config.set_main_option("sqlalchemy.url", settings.database_url.replace("%", "%%"))

if config.config_file_name is not None:
    fileConfig(config.config_file_name)

target_metadata = Base.metadata


def _load_preflight():
    """preflight.py next to this file, by path: alembic doesn't put this
    folder on sys.path, and the app package may be an older release."""
    spec = importlib.util.spec_from_file_location("renar_alembic_preflight", Path(__file__).with_name("preflight.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def run_migrations_offline() -> None:
    context.configure(
        url=settings.database_url,
        target_metadata=target_metadata,
        literal_binds=True,
        dialect_opts={"paramstyle": "named"},
    )
    with context.begin_transaction():
        context.run_migrations()


def run_migrations_online() -> None:
    connectable = engine_from_config(
        config.get_section(config.config_ini_section, {}),
        prefix="sqlalchemy.",
        poolclass=pool.NullPool,
    )
    with connectable.connect() as connection:
        _load_preflight().check(connection)
        connection.commit()  # end the check's implicit transaction before alembic opens its own
        context.configure(
            connection=connection,
            target_metadata=target_metadata,
        )
        with context.begin_transaction():
            context.run_migrations()


if context.is_offline_mode():
    run_migrations_offline()
else:
    run_migrations_online()
