## Testing

Trim the query before tokenizing it. See #131 and [the parser](https://example.com/parser).

- [x] **Empty input** returns an empty result.
- [ ] Verify *whitespace* and `#literal`.

> Preserve the original query in the diagnostics.

| Query | Tokens |
| --- | ---: |
| empty | 0 |
| word | 1 |

```js
// A literal # is part of the test case.
const query = "#not-a-heading";

const cases = [
  "a query with leading whitespace",
  "a query with trailing whitespace",
  "a query with # inside a phrase",
  "a query with multiple words",
  "a query with a blank line",
  "a query with no matching tokens",
];
expect(parse(query)).toEqual(["#not-a-heading"]);
```

The example above is a single code block.
