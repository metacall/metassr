# Route Handlers

Route handlers are API endpoints that live in `src/api/`. The file extension selects
the MetaCall loader, and the file path becomes the URL under `/api/`.

```js
// src/api/hello.js
function GET() {
    return JSON.stringify({
        status: 200,
        body: { message: "Hello from MetaSSR!" },
    });
}

module.exports = { GET };
```

- `src/api/users/list.js` → `/api/users/list`
- Handlers export top-level `GET`, `POST`, `PUT` and `DELETE` functions.
- The handler receives one JSON-encoded string argument:
  `{ url, method, headers, query, body, params }`.
- Handlers return a JSON-encoded string with `status`, optional `headers`, and `body`.
- The npm payload ships the `node`, `typescript` and `python` loaders; check with
  `npm view metassr loaders`.
- API routes are registered by `metassr dev` and `metassr start`. They are not part
  of a plain static export of `dist/`.

The full reference, including the request/response contract, examples, errors and
deployment notes, lives on the MetaSSR site:

**<https://metassr.metacall.io/docs/route-handlers>**
