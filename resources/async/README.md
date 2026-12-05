# Leonida callback combinators

Original GPL-3.0-or-later Lua 5.4 implementation of `parallel`, `parallelLimit` and `series`. Import with `local Async = exports.async:getSharedObject()`.

Tasks receive `done(result)` and final results retain input order. Duplicate completions are ignored. Lists are capped at 256 tasks and concurrency at 32. See `../es_extended/COMPATIBILITY.md` for the API contract and provenance. The requested upstream repository returned HTTP 404; no unavailable upstream source or license was assumed.
