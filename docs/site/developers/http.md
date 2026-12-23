---
title: HTTP requests
description: Send requests from the server to the web with Http, read the response, and await it or not.
audience: developers
order: 11
section: Scripting
---

# HTTP requests

[`Http`](ref:class/Http) sends requests from the server to the web: a webhook, your own site's
API. Each request returns a [`Promise`](ref:class/Promise) of a response.

```lua
Command.Register('status', function()
    local response = Http.Get('https://example.com/status'):Await()
    print(response.status, response.body)
end)
```

## Sending

| Call | Sends |
| --- | --- |
| [`Http.Get(url, headers?)`](ref:function/Http.Get) | A `GET`. |
| [`Http.Post(url, body, headers?)`](ref:function/Http.Post) | A `POST` with a body. |
| [`Http.Request(options)`](ref:function/Http.Request) | Any request: a method, a body, headers, and whether to follow redirects. |

- `headers` is a table of request headers by name; a value is a string or a number.
- A **string body** is sent as it is. A **table body** is sent as JSON, with
  `Content-Type: application/json` unless the headers name a content type. A vector in it
  becomes an object of its fields; an API object in it is an error.

```lua
Player.OnJoining(function(player)
    Http.Post('https://example.com/joins', { name = player.Name, account = player.Account })
end)
```

`Http.Request` takes one table, an [`HttpRequestOptions`](ref:shape/HttpRequestOptions):

| Field | Meaning |
| --- | --- |
| `url` | An `http://` or `https://` address. |
| `method` | `'GET'` if left out; any method, such as `'PUT'` or `'DELETE'`. |
| `body` | A string, sent as it is, or a table, sent as JSON. |
| `headers` | Request headers, by name. |
| `followRedirects` | `false` answers a redirect as it is (its status and `location` header) instead of following it. True if left out. |

A key the options do not have is an error that names the closest one.

```lua
Command.Register('removeitem', function()
    local response = Http.Request({
        url = 'https://example.com/items/7',
        method = 'DELETE',
        headers = { Authorization = 'Bearer your-token' },
    }):Await()
    print(response.ok)
end)
```

## The response

The promise resolves with an [`HttpResponse`](ref:shape/HttpResponse):

| Field | Type | Meaning |
| --- | --- | --- |
| `status` | `integer` | The HTTP status; 0 when there was no answer. |
| `ok` | `boolean` | True for a status of 200 to 299. |
| `body` | `string?` | The body, whatever the status: a 404 or a 500 has its body too. `''` for an empty body; nil only when there was no answer. |
| `headers` | `table` | The answer's headers by lower-case name; reading them in any case works (`headers['Content-Type']`). A header sent more than once is a list. |
| `error` | `string?` | Why there was no answer: the host was not found, the connection was refused, it timed out, the answer was too large, or there were too many redirects. |

**The promise never rejects.** A request that got no answer is a response too, with `status` 0
and the reason in `error`:

```lua
Command.Register('check', function()
    local response = Http.Get('https://example.com/'):Await()
    if response.status == 0 then
        print('No answer: ' .. response.error)
    elseif not response.ok then
        print('Answered ' .. response.status .. ': ' .. response.body)
    end
end)
```

A JSON answer is read with [`Json.Decode`](ref:function/Json.Decode):

```lua
Command.Register('motd', function()
    local response = Http.Get('https://example.com/motd.json'):Await()
    if response.ok then
        print(Json.Decode(response.body).text)
    end
end)
```

## Awaiting or not

- **Await** it: [`promise:Await()`](ref:method/Promise:Await) waits in this thread and returns
  the response. A handler, a command, a timer and a thread may wait; see
  [Threads and timers](threads-and-timers.md).
- **Do not wait**: [`promise:Then(fn)`](ref:method/Promise:Then) calls `fn(response)` when the
  answer comes, and the code goes on at once. `fn` runs in the code that settled the promise, so
  it should not wait.
- Or neither: a request whose answer does not matter is simply sent.

```lua
Player.OnJoining(function(player)
    Http.Get('https://example.com/welcome'):Then(function(response)
        print('The site answered ' .. response.status)
    end)
    print(player.Name .. ' joined')
end)
```

## Limits

For each resource:

- Only `http://` and `https://` addresses.
- **30 seconds** a request, from sending to the last byte of the answer, redirects included.
- **16 MiB** an answer's body.
- **5 redirects** followed.
- **32 requests going at once**, and 256 more waiting for a turn. One more is an error in the
  script.
- A request still out when its resource stops is forgotten.

An error in the script, not a response, is also what an address that is not `http://` or
`https://`, a method that is not one word, or a header HTTP cannot carry gives. Everything that
happens after sending is a response.

Keep tokens and webhook addresses out of the script: the owner writes them in
`secrets.toml` (`shop_webhook = "https://example.com/hook"` under `[variables]`), and the script reads them with
[`Server.GetSetting`](ref:function/Server.GetSetting). See [Security](security.md).

```lua
local webhook = Server.GetSetting('shop_webhook', '')

Player.OnJoining(function(player)
    if webhook ~= '' then
        Http.Post(webhook, { content = player.Name .. ' joined' })
    end
end)
```
