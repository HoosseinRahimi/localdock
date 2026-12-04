"""Minimal FastAPI fixture used for manual LocalDock discovery verification.

Run from the repository root:

    python -m uvicorn tests.fixtures.fastapi_app:app --host 127.0.0.1 --port 8000

It intentionally exposes a small HTML dashboard plus an OpenAPI document so the
classifier has realistic evidence to inspect.
"""

from fastapi import FastAPI
from fastapi.responses import HTMLResponse

app = FastAPI(title="LocalDock Fixture API", version="1.0.0")


@app.get("/", response_class=HTMLResponse)
def dashboard() -> str:
    return """
    <!doctype html>
    <html lang="en">
      <head><title>LocalDock Fixture API</title></head>
      <body>
        <main>
          <h1>LocalDock Fixture API</h1>
          <p>FastAPI development service used to verify listener discovery.</p>
        </main>
      </body>
    </html>
    """


@app.get("/api/health")
def health() -> dict[str, str]:
    return {"status": "ok", "service": "localdock-fixture"}
