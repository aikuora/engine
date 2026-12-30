"""What the component does: runs one script with the agent's tools as functions.

A script has only the modules imported here, since a component imports nothing once it is built.
"""

import abc  # noqa: F401
import ast
import asyncio
import base64  # noqa: F401
import bisect  # noqa: F401
import calendar  # noqa: F401
import collections.abc  # noqa: F401
import contextlib  # noqa: F401
import copy  # noqa: F401
import csv  # noqa: F401
import dataclasses
import datetime
import decimal  # noqa: F401
import difflib  # noqa: F401
import enum  # noqa: F401
import fractions  # noqa: F401
import functools  # noqa: F401
import hashlib  # noqa: F401
import heapq  # noqa: F401
import html  # noqa: F401
import io
import itertools  # noqa: F401
import json
import math  # noqa: F401
import numbers  # noqa: F401
import operator  # noqa: F401
import pathlib
import pprint  # noqa: F401
import random  # noqa: F401
import re  # noqa: F401
import selectors
import statistics  # noqa: F401
import string  # noqa: F401
import sys
import textwrap  # noqa: F401
import time
import traceback
import types  # noqa: F401
import typing  # noqa: F401
import unicodedata  # noqa: F401
import urllib.parse  # noqa: F401
import uuid  # noqa: F401
import zoneinfo._common

# What `datetime.strptime` imports the first time it is called.
import _strptime  # noqa: F401
import tzdata
import wit
from componentize_py_types import Err
from wit.imports.aikuora.script_v0_1 import host

# The file name of a script in its own errors.
SCRIPT = "<script>"
# The most characters of one text the host is given: over every limit it checks, so what is cut is
# refused all the same, and under what it takes from a component in one call.
LONGEST = 128 * 1024
# The most characters the inputs of one `together` hold, all of them as JSON.
TOGETHER = 512 * 1024


def keep_time_zones():
    """Reads every time zone while the component is built: a script has no file to read them from."""
    root = pathlib.Path(tzdata.__file__).parent / "zoneinfo"
    files = {str(path.relative_to(root)): path.read_bytes() for path in root.rglob("*") if path.is_file()}
    zones = {name: data for name, data in files.items() if data[:4] == b"TZif"}

    def load_tzdata(key):
        if key not in zones:
            raise zoneinfo.ZoneInfoNotFoundError(f"No time zone found with key {key}")
        return io.BytesIO(zones[key])

    zoneinfo._common.load_tzdata = load_tzdata
    zoneinfo.available_timezones = lambda: set(zones)


class Nothing(selectors.SelectSelector):
    """Waits for nothing: what `asyncio` sleeps moves only the loop's own clock."""

    now = 0.0

    def select(self, timeout=None):
        self.now += timeout or 0
        return []


class Loop(asyncio.SelectorEventLoop):
    """An event loop without the pair of sockets the usual one opens."""

    def __init__(self):
        self.nothing = Nothing()
        super().__init__(self.nothing)

    def time(self):
        return self.nothing.now

    def _make_self_pipe(self):
        pass

    def _close_self_pipe(self):
        pass

    def _write_to_self(self):
        pass


def sleep(_seconds):
    raise RuntimeError("a script cannot wait on the clock")


keep_time_zones()
asyncio.events.new_event_loop = asyncio.new_event_loop = Loop
time.sleep = sleep


class ToolError(Exception):
    """A tool that failed or was refused, with why."""


class Printed(io.TextIOBase):
    def writable(self):
        return True

    def write(self, text):
        host.print(text[:LONGEST])
        return len(text)


def plain(value):
    """What JSON lacks, as the nearest it has: a sequence, a mapping or a text."""
    if isinstance(value, (set, frozenset, collections.abc.KeysView, collections.abc.ValuesView)):
        return list(value)
    if isinstance(value, (datetime.date, datetime.time)):
        return value.isoformat()
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return dataclasses.asdict(value)
    return str(value)


def as_json(value):
    return json.dumps(value, default=plain, allow_nan=False)


def told(digits):
    """An integer as JSON carries it exactly to any reader: one that needs over 64 bits, as text."""
    number = int(digits)
    return number if -(2**63) <= number < 2**64 else digits


def as_result(value):
    text = as_json(value)
    if re.search(r"\d{19}", text):
        text = json.dumps(json.loads(text, parse_int=told))
    return text[:LONGEST]


def function_of(tool):
    """The function a script calls `tool` with, its arguments by name or in the input's order."""

    def call(*args, **kwargs):
        if len(args) > len(tool.fields):
            raise TypeError(f"{tool.name}() takes {len(tool.fields)} arguments but {len(args)} were given")
        given = dict(zip(tool.fields, args))
        for name in given.keys() & kwargs.keys():
            raise TypeError(f"{tool.name}() got two values for `{name}`")
        try:
            return json.loads(host.call(tool.name, as_json({**given, **kwargs})[:LONGEST]))
        except Err as refused:
            raise ToolError(refused.value) from None

    call.__name__ = tool.name
    call.__doc__ = tool.description
    return call


@dataclasses.dataclass(frozen=True)
class Outcome:
    """How a tool went with one input of `together`."""

    input: object
    state: str
    output: object = None
    error: str | None = None


def together_of(functions):
    """`together`, which calls one of `functions`, each with its tool's name, with many inputs."""

    def together(tool, inputs):
        """Calls `tool` with each of `inputs`, and gives an `Outcome` for each, in their order."""
        name = functions.get(tool) if callable(tool) else None
        if name is None:
            raise TypeError("together() takes one of your tools, and then a list of its inputs")
        inputs = list(inputs)
        texts = [as_json(each)[:LONGEST] for each in inputs]
        if sum(map(len, texts)) > TOGETHER:
            raise ToolError(f"{name}: its inputs together are over 512 KiB")
        try:
            ended = json.loads(host.together(name, texts))
        except Err as refused:
            raise ToolError(refused.value) from None
        return [outcome_of(given, each) for given, each in zip(inputs, ended, strict=True)]

    return together


def outcome_of(given, ended):
    output = ended.get("output")
    return Outcome(given, ended["state"], None if output is None else json.loads(output), ended.get("error"))


def value_of(text, names):
    """Runs `text` and gives its last expression's value, or `None` when it ends in a statement."""
    tree = ast.parse(text, SCRIPT)
    last = tree.body.pop() if tree.body and isinstance(tree.body[-1], ast.Expr) else None
    exec(compile(tree, SCRIPT, "exec"), names)
    if last is None:
        return None
    return eval(compile(ast.Expression(last.value), SCRIPT, "eval"), names)


def failure_of(error):
    lines = [frame.lineno for frame in traceback.extract_tb(error.__traceback__) if frame.filename == SCRIPT]
    line = lines[-1] if lines else getattr(error, "lineno", None)
    message = getattr(error, "msg", None) or str(error)
    return wit.Failure(f"{type(error).__name__}: {message}"[:LONGEST], line)


@wit.guest
class Script(wit.WorldExports):
    def run(self, tools, text):
        sys.stdout = sys.stderr = Printed()
        names = {"__name__": "__main__", "ToolError": ToolError}
        functions = {tool.name: function_of(tool) for tool in tools}
        names["together"] = together_of({function: name for name, function in functions.items()})
        names |= functions
        try:
            return as_result(value_of(text, names))
        except BaseException as error:
            raise Err(failure_of(error)) from None
