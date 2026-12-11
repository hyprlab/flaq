"""Calls' keys (docs/ENCRYPTION.md#calls), as a reference: a call key
wrapped for each person in the call, and the key its media is sealed with,
byte for byte as crates/flaq-core/src/call_key.rs does them. Built on
tools/flaqcrypto.py's envelopes.
"""

import flaqcrypto as fc


def label(conv_id: int, call_id: int, gen: int, recipient_id: int, version: int) -> str:
    return f"flaq/call|{conv_id}|{call_id}|{gen}|{recipient_id}|{version}"


def wrap(
    secret,
    conv_id,
    call_id,
    gen,
    recipient_id,
    version,
    recipient_public,
    wrapper,
    wrapper_id,
    wrapper_kv,
    recipient_kem=None,
):
    to = label(conv_id, call_id, gen, recipient_id, version)
    return fc.wrap_labeled(
        to, secret, version, recipient_public, wrapper, wrapper_id, wrapper_kv, recipient_kem
    )


def unwrap(env: dict, conv_id, call_id, gen, me_id, version, me, wrapper_signing_key: str) -> bytes:
    return fc.unwrap_labeled(env, label(conv_id, call_id, gen, me_id, version), me, wrapper_signing_key)


def media_key(secret: bytes, conv_id: int, call_id: int, gen: int) -> bytes:
    """What the call's frames are sealed with, under LiveKit's frame encryption."""
    return fc.hkdf(secret, f"flaq/media|{conv_id}|{call_id}|{gen}")
