# Feature map

| Feature | Covers |
| --- | --- |
| [Web search](web-search.md) | Results, limits, failures, bad arguments |
| [Serving MCP clients](serving.md) | Allowed hosts, session close, configuration |

## Baseline preconditions

- Launch and Doctor in [SKILL.md](../SKILL.md) passed, and this is the same shell. The commands use its functions.
- The features stand alone. Run the last step of Web search last, because it stops the stub.

## Proof rules

- Compare the tool result with the request in `stub.log`. A good answer without a request is not proof.
- A failure passes only with `"isError":true` and a message that a person can use.
- The API key must never appear in a result.
