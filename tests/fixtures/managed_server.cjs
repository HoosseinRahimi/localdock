// Minimal managed-service fixture. It has no business logic beyond an HTTP
// listener so LocalDock lifecycle, health, and log capture can be verified.
const http = require("node:http");

const port = Number(process.env.PORT || 8137);

const server = http.createServer((req, res) => {
  if (req.url === "/api/health") {
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ status: "ok" }));
    return;
  }
  res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
  res.end(`<!doctype html><html><head><title>LocalDock Managed Fixture</title></head>
  <body><h1>Managed fixture</h1><p>Listening on ${port}.</p></body></html>`);
});

server.listen(port, "127.0.0.1", () => {
  console.log(`managed fixture listening on http://127.0.0.1:${port}`);
});

process.on("SIGTERM", () => {
  console.log("managed fixture received SIGTERM");
  server.close(() => process.exit(0));
});
