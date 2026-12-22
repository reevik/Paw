# Grafana

The Grafana tab shows one Grafana dashboard, drawn by the plugin from
Grafana's own data. Use its tools when the user asks about what a dashboard
shows (a spike, a value, an error rate), or to bring up a dashboard.

- `grafana__shown` first: the dashboard, its time range, variables and a
  summary of every panel (last / min / max / mean per series, with units).
  That's usually enough to answer.
- `grafana__panel_data` for one panel's points or table rows, when the
  summary isn't enough (when did it start, what's the trend). Ask for few
  points (the default 60) unless you need more.
- `grafana__search` finds dashboards by title; `grafana__open` shows one (a
  uid from search, a title, or a Grafana link the user pasted).
- Several Grafana instances can be set up; `grafana__shown` lists them
  (`instances`) and says which is current. `grafana__search` and
  `grafana__open` take `instance` to switch (a pasted link picks its own).
- `grafana__set_time` changes the time range: Grafana's syntax (`now-6h`,
  `now-7d`, `now/d` for today, `now-1d/d` for yesterday) or ISO times. Say
  what you changed.

Values come with the panel's unit already applied in `shown` (e.g.
"512 MiB", "37.5%"); `panel_data` gives raw numbers and names the unit.
A panel the plugin can't draw yet still lists its type; its data may be
missing. If the tab says Grafana isn't set up, tell the user to run
`/grafana setup <url>`: never ask them for a token in the chat.
