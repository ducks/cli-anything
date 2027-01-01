# Offline sitemap discovery

Use public, reviewed snapshots. The commands read local files, print one
deterministic JSON object with `schema_version: 1`, and never request pages
or follow child indexes. A successful comparison exits zero even with changes.

```sh
cli-anything sitemap inspect today.xml
cli-anything sitemap routes today.xml
cli-anything sitemap routes today.xml --pattern '/en/items/{category}/{name+}' |
  jq -r '.rows[].fields | [.category, .name] | @tsv'
cli-anything sitemap diff yesterday.xml today.xml | jq '.added, .removed'
```

## Reading the results

- `inspect` counts entries, unique normalized URLs, origins, path depths
  (nonempty segments) and possible language prefixes.
- `routes` groups each origin separately. Two-letter prefixes with an optional
  two-letter region are treated as locales when different prefixes share a
  nonempty suffix. The first section stays literal. Three or more distinct
  suffixes suggest a variable route. Nested suffixes with at least two groups
  of at least two items each suggest a group field. Review guesses manually.
  `urls` counts localized URLs. `distinct_paths` and `groups` count paths
  after locale grouping.
- `--pattern` matches the whole path across all origins. Each named field
  captures one nonempty segment. A final `{name+}` also captures embedded
  slashes. Names must be unique and use ASCII letters, digits or underscores.
  Captures are strings without type checks, including `{locale}`. Check origins
  before consuming rows. Percent escapes remain intact so decoding can happen
  after splitting. Rows are sorted by normalized URL.
- `diff` compares sorted unique URL sets. Changes to timestamps, alternate
  links, order or duplicates alone do not count as additions or removals.

## Boundaries

Use UTF-8 uncompressed XML (`urlset` or `sitemapindex`) or a JSON array of
absolute HTTP(S) URL strings for a URL set. Only direct entry locations count.
Compare indexes with indexes and URL sets with URL sets. Each file is capped
at 50 MiB and 50,000 entries. XML has a million-node limit. Each URL is
limited to 8,192 bytes. Credential-bearing authorities are rejected. The URL
parser normalizes hosts and dot segments. Queries and fragments are discarded
before deduplication. Check `redacted` for affected entries and `collapsed`
for duplicate counts. Query-driven pages can collapse together. Hosts and
paths remain visible, so keep sensitive sources and reports private.

## STACKED validation

Using a local copy of [the public sitemap](https://stackedtcg.com/sitemap.xml),
we reviewed the inferred routes and assigned meaningful capture names.

```sh
cli-anything sitemap routes stacked.xml --pattern '/en/card/{ecosystem}/{package+}' > catalog.json
cli-anything sitemap routes stacked.xml --pattern '/en/collections/{maintainer}' > maintainers.json
cli-anything sitemap diff previous.json stacked.xml > diff.json
```

The snapshot contained 27,882 URLs in 23 route families. English yielded
13,491 package paths across ten ecosystems and 429 maintainer paths.
After percent decoding, all 71 IDs from Unstacked's public catalog fixture
matched. The previous 27,876-URL inventory differed by three packages each
listed in two languages, with zero removals. These counts describe one
snapshot. A listing alone establishes neither API support nor ownership.
