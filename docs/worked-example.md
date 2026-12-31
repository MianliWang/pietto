# A worked example: one month of a bike-share

How much did each active member spend in March? One ride can have several
repairs. The report needs the repair count and must charge the ride only
once. Work through three independent PostgreSQL examples with the
[published wheel](../README.md#install). No connection is needed.

1. [One file](#the-file) builds the monthly report. Follow the
   [grouping steps](#the-layers-top-to-bottom) to see why the totals work.
2. [One project](#the-project-part) takes date parameters and produces
   ordered lists.
3. [Two modules](#two-modules) share a function and a relationship.

## The file

Save this example as `rides.pietto`. It uses fictional tables and amounts
in cents. The report includes members who rode in the selected month and
are active when the SQL runs.

```pietto
# rides.pietto: one month of an invented bike-share
month_start: Date = "2024-03-01"

short_ride_minutes: Int = 15

shape Member:
    id: Int
    member_no: Int
    name: Text
    joined_on: Date
    paused_until: Timestamp | None

shape Ride:
    id: Int
    member_id: Int
    station_id: Int
    started_on: Date
    minutes: Int
    fee_cents: Int
    late: Bool
    ride_key = unique(id)

shape Repair:
    id: Int
    ride_id: Int

source members: Member = postgres.table("bikes.members")

source rides: Ride = postgres.table("bikes.rides")

source repairs: Repair = postgres.table("bikes.repairs")

def length_band(minutes: Int) -> Int: return 1 if minutes <= 30 else 2

query active_members:
    from members
    where paused_until is None or paused_until <= now()
    select:
        id
        name
        card_no = lpad(Text(member_no), 6, "0")
        renews_on = add_months(joined_on, 12)
        checked_at = now()

query month_rides:
    from rides
    where month_start <= started_on < add_months(month_start, 1)
    select:
        id
        member_id
        station_id
        minutes
        fee_cents
        late
        billed_minutes = max(minutes, short_ride_minutes)

query station_month:
    from month_rides
    group by station_id
    select:
        station_id
        rides_count = count()
        late_rides = sum(1 for r in group if r.late)
        late_fee_cents = sum(r.fee_cents for r in group if r.late)
        typical_minutes = median(minutes)
        slow_minutes = quantile(minutes, 0.9)

query ride_places:
    from month_rides
    let band = length_band(minutes)
    let by_length = window(partition by station_id order by band, id)
    select:
        id
        station_id
        place = row_number() window by_length

query ride_repairs:
    from rides
    let repair = repairs
    left join repair on repair.ride_id == rides.id
    where month_start <= rides.started_on < add_months(month_start, 1)
    group by rides.id, rides.member_id, rides.fee_cents
    select:
        id = rides.id
        member_id = rides.member_id
        fee_cents = rides.fee_cents
        repairs = count(repair.id)

query member_month:
    from ride_repairs
    group by member_id
    select member_id, rides_count = count(), fee_cents = sum(fee_cents), repairs = sum(repairs)

query member_report:
    from member_month
    let member = active_members
    inner join member on member.id == member_month.member_id
    select:
        card_no = member.card_no
        name = member.name
        rides_count
        fee_cents
        repairs
        renews_on = member.renews_on
    order by fee_cents desc
```

Check the file, print its SQL, then change the month for one invocation.

```bash
pietto check --check-mode strict rides.pietto
pietto emit-sql --dialect postgres rides.pietto
pietto emit-sql --dialect postgres --set month_start=2024-04-01 rides.pietto
```

`emit-sql` prints one statement per query. Look for `member_report` and
the `WITH` clause that brings in its dependencies. The sources here use
`postgres.table(...)`. When adapting the example, check the target's
[aggregate support](capabilities.md) for conditional sums, `median` and
`quantile`.

## The layers, top to bottom

**Constants.** `month_start` and `short_ride_minutes` name two fixed values
once, each with its type and one literal; a `Date` is written as
`"YYYY-MM-DD"`. Queries read them by their bare names. `--set
month_start=2024-04-01` changes the value for one `check`, `emit-sql` or
`explain` run, and the SQL is the same as if the file said `"2024-04-01"`.
See [top-level constants](style.md#naming-a-fixed-value-top-level-constants).

**`active_members`: today's members.** `now()` is the time the query runs, in
UTC and without a time zone; every `now()` of one run is the same value. Write
it in a `select:` item or in a `where` comparison, as here.
`Text(member_no)` turns the number into Text, and `lpad(..., 6, "0")` writes
member 42 as `"000042"` and never shortens a longer number, as Python's
`rjust` does. `add_months(joined_on, 12)` is the renewal date: a member who
joined on 2024-02-29 renews on 2025-02-28, the end of the shorter month.

**`month_rides`: one month of rides.** `month_start <= started_on <
add_months(month_start, 1)` is one half-open range: the first day is in it,
the first day of the next month is not. `max(minutes, short_ride_minutes)` is
Python's larger of two values, so a ride is billed at least 15 minutes; it
would be None if either value were None. See
[functions](style.md#text-none-safe-equality-ranges-and-spread).

**`station_month`: counting the rides that match.** In a grouped query,
`group` is the rows of the current group. `sum(1 for r in group if r.late)`
counts the late rides of a station, and `sum(r.fee_cents for r in group if
r.late)` adds their fees; both are 0 when no ride is late. `median(minutes)`
and `quantile(minutes, 0.9)` are the interpolated median and 90th percentile,
as pandas computes them, and are Float. See
[counting the rows that match](style.md#counting-the-rows-that-match).

**Ranking rides.** In `ride_places`, the local name `band` makes the first
sort key visible. `length_band` puts rides of 30 minutes or less first.
The window uses `id` to break ties within each station. You can also
omit the `let band` line and write `order by length_band(minutes), id`
inside the window. See
[ranking by a computed key](style.md#ranking-by-a-computed-key).

**Counting each fee once.** Suppose one member has two rides.

| Ride | Fee in cents | Repairs | Rows after the left join |
| --- | ---: | ---: | ---: |
| 1 | 500 | 2 | 2 |
| 2 | 300 | 0 | 1 |

Summing joined fees per member would give 1,300 cents. Pietto rejects that
query with PIE-S2381. `ride_repairs` groups by ride first, using the
declared key `unique(id)`. For ride 2 the join keeps one row, and
`count(repair.id)` counts zero repairs. Now `member_month` adds up the two
rides and reports **800 cents and two repairs**. See
[totals over a JOIN that repeats rows](style.md#totals-over-a-join-that-repeats-rows-two-levels).

**`member_report`: the result.** It joins the totals to today's members, so a
paused member is left out, and puts the members who paid most first.

## The project part

Create a directory called `bikes-project`. Save this configuration as
`bikes-project/pietto.toml`.

```toml
schema_version = 2

[sources]
include = ["*.pietto"]
```

Save the module as `bikes-project/bikes.pietto`. Run the commands below in
project mode. Checking this module alone would reject the parameters and
correlated queries.

```pietto PIE-S2346 PIE-S2346 PIE-S2345 PIE-S2351 PIE-S2801 PIE-S2345 PIE-S2351 PIE-S2801
shape Member:
    id: Int
    plan: Text | None
    member_key = unique(id)

shape Ride:
    id: Int
    member_id: Int
    station_id: Int
    started_on: Date
    fee_cents: Int
    ride_key = unique(id)

source members: Member = postgres.table("bikes.members")

source rides: Ride = postgres.table("bikes.rides")

query rides_between(start: Date, stop: Date):
    from rides
    where start <= started_on < stop
    select:
        id
        member_id
        fee_cents
        member_cents = sum(fee_cents) window(partition by member_id)
        running_cents = sum(fee_cents) window(partition by member_id order by id)

query per_plan:
    from members
    group by plan
    select plan, n = count()

query plan_members:
    let people:
        capture per_plan
        from members
        where same_value(members.plan, per_plan.plan)
        select:
            id
        order by id
    from per_plan
    select:
        plan
        n
        member_ids = collect people

query member_stations:
    let visited:
        capture members
        from rides
        where rides.member_id == members.id
        select:
            station_id
        order by id
    from members
    select:
        id
        stations = collect visited

query station_patterns:
    from member_stations
    group by stations
    select:
        stations
        members_count = count()
```

Save [the example contract](bikes-project.contract.json) as `contract.json`
beside `bikes-project/pietto.toml`. It maps `members` and `rides` to the
example PostgreSQL tables. In your project, check the column types and
ranges against your data before using those
[contract values](project-package.md#emission-contract-values). Paths to
contracts are relative to the project root. Read each statement between the
lines `sql:` and `end sql`. Without `--format text` the second command prints
all of them in one long line of JSON.

```bash
pietto check --project bikes-project
pietto emit-sql --project bikes-project --all --dialect postgres \
    --emission-contract contract.json --format text
```

**Totals beside each ride.** `rides_between` takes two `Date` parameters.
A Python caller can pass
`parameters={"start": date(2024, 3, 1), "stop": date(2024, 4, 1)}`
after importing `date` from `datetime`. The single file above uses a
constant. `sum(fee_cents) window(partition by member_id)` puts the
member's total beside each ride. Adding `order by id` gives a running
total. See
[totals beside each row](style.md#totals-beside-each-row-aggregate-windows)
and [a project query's parameters](style.md#a-project-querys-parameters).

**`per_plan` and `plan_members`: the rows of each group.** Group in one query,
then collect in a second query that reads it. The let `people` captures a
plan's row and keeps the members of that plan; `same_value` is also True when
both plans are None, so the members without a plan get their own list. See
[group, then collect](style.md#the-rows-of-each-group-group-then-collect).

**`member_stations` and `station_patterns`: grouping by a list.** Each member
gets the stations of their rides, ordered by ride id; `order by id` ends in
the ride's unique key, so the order never ties. Grouping by that list counts the
members who rode from the same stations in the same order. See
[grouping by a collected list](style.md#grouping-by-a-collected-list).

This contract targets PostgreSQL. MySQL supports some typed date
parameters and [running totals](../examples/README.md#mysql), but cannot
emit the collected lists here. Recheck each query with sources and a
contract for the selected target.

## Two modules

A project can declare a `def` and a relationship once, in one module, and use
them in another. Put the same `pietto.toml` and two modules in a directory,
`bikes-modules`. `models.pietto` declares the members, the rides, the
`length_band` def and the `member_rides` relationship, and exports what
another module may use; a single file only warns at its `export`:

```pietto PIE-S2708
export (
    source members,
    source rides,
    def length_band,
    relationship member_rides,
)

shape Member:
    id: Int
    name: Text

shape Ride:
    id: Int
    member_id: Int
    minutes: Int

shape MemberRides:
    member_id: Int
    rides_count: Int

source members: Member = postgres.table("bikes.members")

source rides: Ride = postgres.table("bikes.rides")

def length_band(minutes: Int) -> Int: return 1 if minutes <= 30 else 2

relationship member_rides(member: Member, counted: MemberRides): member.id == counted.member_id
```

`report.pietto` imports them; as a single file it knows none of the imported
names, so the block shows the codes a single-file check reports:

```pietto PIE-S2708 PIE-S2301 PIE-S2103 PIE-S2301 PIE-S2301 project PIE-S2701
from "models.pietto" import (
    source members,
    source rides,
    def length_band,
    relationship member_rides,
)

query ride_bands:
    from rides
    select id, member_id, band = length_band(minutes)

query rides_per_member:
    from rides
    group by member_id
    select member_id, rides_count = count()

query member_ride_counts:
    from members
    let counted = rides_per_member
    left join counted on member_rides(members, counted)
    select name = members.name, rides_count = counted.rides_count
```

Save [the two-module contract](bikes-modules.contract.json) as
`bikes-modules/contract.json`. This example uses different fields and
declares its sources in `models.pietto`.

```bash
pietto check --project bikes-modules
pietto emit-sql --project bikes-modules --all --dialect postgres \
    --emission-contract contract.json --format text
```

**`models.pietto`: what other modules may use.** `export (...)` names each
declaration with its kind, one per line. The shapes are not exported: a
module that reads `rides` or calls `member_rides` does not name them. See
[a def from another module](style.md#a-def-from-another-module) and
[a relationship from another module](style.md#a-relationship-from-another-module).

**`report.pietto`: the imports.** `from "models.pietto" import (...)` binds
each item by its own name and kind. `ride_bands` calls `length_band` as if it
were declared in `report.pietto`; the SQL is the same as for a local def, a
`CASE` over `minutes`.

**`rides_per_member` and `member_ride_counts`: a query's rows in a
relationship.** `member_rides` takes a `MemberRides` row; the rows of
`rides_per_member` bind it, because its columns `member_id` and
`rides_count` have the names and types of the shape's fields. A member
without rides is kept, with a `rides_count` of None. See
[joining another input](style.md#joining-another-input).

Moving the def and the relationship into `report.pietto` changes no byte of
the SQL; `compile_query` and a bundle that `export_bundle` wrote and
`load_bundle` read carry that SQL too. To target MySQL, use
`mysql.table(...)` sources and a [MySQL contract](project-package.md#emission-contract-values)
for the columns in `models.pietto`.
