"""Shared fixtures. Hardware tests use the real sound card and skip when it is missing."""

from __future__ import annotations

import pytest


@pytest.fixture(scope="session")
def backend():
    try:
        from multiaudio.backend import default_backend

        be = default_backend()
        devices = be.list_outputs()
    except Exception as exc:  # no audio stack at all (CI box, container)
        pytest.skip(f"no audio backend: {exc}")
    if not any(d.is_default for d in devices):
        pytest.skip("no default output device")
    return be


@pytest.fixture(scope="session")
def devices(backend):
    return backend.list_outputs()


@pytest.fixture(scope="session")
def source(devices):
    return next(d for d in devices if d.is_default)


@pytest.fixture(scope="session")
def outputs(devices, backend):
    outs = [d for d in devices if not d.is_default]
    if not outs:
        pytest.skip("needs a second output device (plug in earphones / pair buds)")
    if not backend.supports_loopback:
        pytest.skip("this OS cannot capture system audio")
    return outs


def pytest_collection_modifyitems(items):
    for item in items:
        if "hardware" in item.nodeid:
            item.add_marker(pytest.mark.hardware)
