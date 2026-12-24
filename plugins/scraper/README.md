# Scraper

New messages and updates from your team's tools, in one feed in a Paw tab,
which Paw Agent can read and search.

| Scraper | Brings in | Parameters |
|---|---|---|
| `slack` | a channel's messages | `channel` (C0123…), `days` (1) |
| `confluence` | pages and blog posts created or changed | `base` (Cloud: `https://you.atlassian.net/wiki`), `space`, `days` (7), `auth` (`Bearer`, or `Basic` for Cloud) |
| `github-pr-comments` | review comments on a repository's pull requests | `repo` (owner/name), `days` (7), `base` (Enterprise: `https://github.example.com/api/v3`) |

```
/scrape add slack channel=C0123ABCD --name deploys
/scrape add confluence base=https://wiki.example.com space=ENG
/scrape add github-pr-comments repo=reevik/Paw
/scrape run              # every source; /scrape run deploys for one
/scrape refetch deploys  # drop its items and scrape again (token kept)
/scrape                  # the feed
```

Slack shows names, not ids: the author, `<@U…>` mentions, `#channels` and
`@groups` are looked up (and remembered). That needs the token's scopes
`users:read`, `channels:read` (`groups:read` for private channels) and
`usergroups:read`, besides `channels:history`; without one, that id stays
(the run says which scope is missing).

In the feed, click an item's header (or Return) to open it whole; in an open
item, click a ↗ link to open it in your browser. A scraper can give links
with its items (`links: [{ text, url }]`); bare URLs in the text are found too.

Each source remembers where its last run stopped (a cursor), so a run brings
in only what's new. The newest 150 items of each source are kept.

**Tokens:** when you add a source, Paw asks for its token in its own field,
keeps it in the Keychain and sends it only to the source's host. The plugin
never sees it. Paw also asks once before the plugin reaches a new host.

**Paw Agent** can list the sources (`scraper__sources`), read and search the
feed (`scraper__items`) and scrape again (`scraper__run`). For example: "What
did the review comments on Paw say this week?"

To scrape on a schedule, a [factory](../../docs/factories.md) with a `trigger: { every: 1h }`
can ask Paw Agent to scrape and summarize.

## Your own scrapers

### Without code: a JSON spec

```
/scrape define {"id":"jira-updates","name":"Jira updates",
  "params":{"base":{"required":true},"jql":{"default":"project = PAW"},"days":{"default":"1"}},
  "origin":"{base}",
  "secret":{"label":"Jira personal access token","scheme":"Bearer"},
  "request":{"url":"{base}/rest/api/2/search","query":{"jql":"{jql} AND updated >= -{days}d ORDER BY updated","fields":"summary,updated,reporter"}},
  "items":"issues",
  "map":{"id":"{key}@{fields.updated}","time":"fields.updated","title":"{key} {fields.summary}","author":"fields.reporter.displayName","url":"{base}/browse/{key}","kind":"issue"},
  "cursor":"time"}
/scrape add jira-updates base=https://jira.example.com
```

| Key | What it is |
|---|---|
| `id`, `name`, `description` | the scraper (id: lowercase letters, digits, `-`) |
| `params` | what `/scrape add` takes: `{ "name": { "description", "default", "required" } }` |
| `origin` | the host its requests go to, and the only one (its token goes only there) |
| `secret` | `{ "label", "detail", "scheme" }` (`Bearer`, `Basic`, `token`, or `""` for the bare token in `Authorization`), or `null` |
| `request` | `{ "url", "method", "query", "headers", "body" }` |
| `items` | where the list is in the JSON answer (`data.results`) |
| `map` | an item's fields: `id` and `time` (required), `title`, `text`, `author`, `url`, `kind`, `meta` |
| `cursor` | `"time"`: the newest item's time is the next run's `{cursor}`, and older items are dropped; or a path in the answer (a page token) |

In strings, `{name}` is a parameter and `{cursor}` is the last cursor (`""` at
first). In `map`, a bare value is a path in the item (`fields.reporter.name`),
and a string with `{path}` fills paths in. `/scrape undefine <id>` removes the scraper.

### In code: `defineScraper`

For paging, several requests per run or reshaping the data, add a scraper to
`main.js` (your copy, installed from a folder on your Mac), below the examples:

```js
defineScraper({
  id: "gitlab-mr-notes",
  name: "GitLab MR comments",
  description: "Comments on a project's merge requests.",
  params: {
    project: { description: "The project's id or path (group/name)", required: true },
    base: { description: "GitLab's API", default: "https://gitlab.com/api/v4" },
    days: { description: "How far back the first run goes", default: "7" },
  },
  origin: (p) => p.base,
  secret: { label: "GitLab token", detail: "A token with read_api.", scheme: "Bearer" },
  async scrape({ params, cursor, http }) {
    const since = cursor || new Date(Date.now() - params.days * 86400e3).toISOString();
    const p = encodeURIComponent(params.project);
    const mrs = await http(`/projects/${p}/merge_requests`, { query: { updated_after: since, per_page: 50 } });
    const items = [];
    for (const mr of mrs) {
      const notes = await http(`/projects/${p}/merge_requests/${mr.iid}/notes`, { query: { sort: "asc", per_page: 100 } });
      for (const n of notes) if (!n.system && n.updated_at > since)
        items.push({ id: `${n.id}@${n.updated_at}`, time: n.updated_at, kind: "MR comment",
          title: `!${mr.iid} ${mr.title}`, author: n.author.username, text: n.body, url: mr.web_url });
    }
    const newest = items.reduce((m, i) => (i.time > m ? i.time : m), since);
    return { items, cursor: newest };
  },
});
```

- `scrape({ params, cursor, http, source })` gets the source's parameters and
  the cursor its last run returned (`null` the first time), and returns
  `{ items, cursor }`.
- `http(pathOrUrl, { method, query, headers, body })` returns the parsed JSON.
  A path is relative to `origin`; another host is refused. The token goes in
  `Authorization` as `<scheme> <token>` (`scheme` may be a function of the
  parameters).
- An item needs an `id` (unique in the source: add the update time to see
  edits again) and a `time`; items already in the feed are skipped.
- A run may throw: the error shows in the feed and in `/scrape sources`, and
  the cursor stays where it was.

## Events: start factories from new items

Each new item goes out as an event on its scraper's topic (`slack`,
`confluence`, `github-pr-comments`, or a custom scraper's `topic`, default its
id). The event's data is the item: `source` (the source's name), `title`,
`text`, `author`, `time`, `url`, `links`. A source's first run and `/scrape
refetch` don't send events (that's the past), and a run sends 50 at most.

A factory starts a run per event with a topic trigger:

```yaml
name: Slack incident triage
trigger:
  topic: slack
  match: "incident|outage|sev[12]"   # optional: only events whose JSON matches
nodes:
  - id: triage
    prompt: Read the Slack message in the trigger and say what to do.
```

To check the trigger without Slack: `/event slack incident!` in any tab, or `curl -X POST -d '{"text":"incident!"}' http://127.0.0.1:4747/events/slack`.
