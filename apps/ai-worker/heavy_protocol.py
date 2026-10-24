"""What the heavy AI services' modes (speech, separation) share of their
protocol (docs/ai-service-protocols.md): the error body and its codes.

A refusal is ``{"error": {"code", "message"}}`` with the protocol's status
for the code, so the backend tells a voice it does not know (422) from a text
that is too long (413) without reading prose. main.create_app turns a
:class:`ProtocolError` raised by a route into that body.
"""

from __future__ import annotations

STATUS = {
    "invalid_request": 400,
    "unauthorized": 401,
    "not_found": 404,
    "busy": 409,
    "too_large": 413,
    "unsupported_media": 415,
    "unsupported": 422,
    "failed": 500,
}

MESSAGE_MAX_CHARS = 1000


class ProtocolError(Exception):
    def __init__(self, code: str, message: str):
        if code not in STATUS:
            raise ValueError(f"not a code of the protocol: {code}")
        super().__init__(message)
        self.code = code
        self.message = message[:MESSAGE_MAX_CHARS]

    @property
    def status(self) -> int:
        return STATUS[self.code]

    def body(self) -> dict:
        return {"error": {"code": self.code, "message": self.message}}
