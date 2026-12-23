# Contributing to Gyre

Thank you for helping. Bug reports, fixes, tests, documentation and code review are all welcome.

## Found a security problem?

Do not open a public issue or pull request. Follow [SECURITY.md](SECURITY.md) instead.

## Reporting a bug

Search the existing issues first. If yours is new, open one with:

- what you did, what you expected and what happened
- the commit you are on, your operating system and your browser
- logs or screenshots, with tokens, email addresses and message content removed

## Suggesting a change

For a small fix, open a pull request. For a new feature, a new dependency or a change to the architecture, open an issue first so we can agree on the approach before you spend time on it.

## Setting up

The [README](README.md) covers the requirements and the Google OAuth client that sign-in needs. In short:

```bash
just setup       # create .env and local certificates, install dependencies
just docker_up   # build and start the stack on http://localhost:3000
```

Use your own Google Cloud project and a test Gmail account. Never commit `.env`, keys, tokens or real email content.

## Making a change

1. Fork the repository and create a branch from `main`.
2. Keep the change to one topic, and follow the layout described in the README. Business rules belong in the `core` crates, not in the HTTP or database code.
3. Add or update tests for any change in behaviour.
4. Run the commands that apply:

   | When you | Run |
   |---|---|
   | Change a route or a request/response type | `just gen-api` |
   | Change a SQL query or add a migration | `just prepare_db` |
   | Change a Rust dependency | `just hakari` |
   | Are ready to open the pull request | `just fmt`, then `just check` |

5. Open a pull request against `main`. Say what changed, why, and how you tested it.

Never edit a migration that has already been merged. Add a new one instead.

## Review

A maintainer reviews every pull request before it is merged, and may ask for changes or decline one that does not fit the project. Workflows on pull requests from outside contributors may wait for a maintainer's approval before they run.

You are responsible for the code you submit, including code written with AI tools. Make sure you understand it and have tested it.

## License of contributions

Gyre is licensed under the [Apache License 2.0](LICENSE). As section 5 of that license sets out, a contribution you intentionally submit for inclusion is under the same license unless you explicitly state otherwise.

Only submit work that you have the right to contribute. If your employer may own what you write, get their permission first. If you include someone else's code, say where it came from and which license it is under.

The maintainers may also use contributions in other versions of Gyre, including closed-source ones, as the Apache License 2.0 allows.
