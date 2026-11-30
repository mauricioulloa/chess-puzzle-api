# Backlog

Ordered by priority, not by effort. Anything measured says so — those numbers
were taken from the live service or the real dataset, not estimated.

Items needing Mauri's own accounts cannot be done unattended; they are marked
**[needs you]**.

---

## 1 · Discoverability: people

The honest diagnosis, measured on the live page: **267 indexable words and 3
crawlable URLs**, and at the time no `robots.txt`, sitemap, favicon, Open
Graph or structured data. Those are now in place; the page count is not.
Three million puzzles behind a single page.

The problem is not missing meta tags. It is that there are no pages.

### 1. Register the site with the search engines — **[needs you]**

The basics are in place: `robots.txt`, `sitemap.xml`, a favicon, canonical
URLs, Open Graph tags with a share image, and schema.org structured data.
What is left needs an account: verify the domain in Google Search Console and
Bing Webmaster Tools, and submit `/sitemap.xml` to each.

### 2. Landing pages per theme and level

The real search play: roughly 50–350 pages ("Fork puzzles", "Mate in two for
beginners"), each with a working board and actual prose explaining the motif.
The theme descriptions now served by `/v1/themes` are a start on that prose.

**Do not** generate a page per puzzle. Three million thin pages is what search
engines classify as spam, and the penalty lands on the whole domain.

### 3. Shareable puzzle URLs — `/puzzle/{id}`

So a person can send someone a specific position. Worth having for sharing
even with most of them `noindex`; weak as a search strategy on its own.

### 4. Per-puzzle preview images

Each shared puzzle previewing as its own position. Much stronger on social,
but X and Facebook do not accept SVG, so this means rasterising to PNG on the
server and carrying an image library in a binary that is currently 14 MB.
Worth it only once sharing is actually happening.

---

## 2 · Discoverability: agents

Search engines are the wrong instrument here. Agents do not crawl — they read
registries. `/llms.txt` and `/mcp` already exist and nothing points at them.

### 5. Submit to the MCP registries — **[needs you]**

The official Model Context Protocol registry, plus Smithery, Glama, mcp.so and
PulseMCP. Mostly a form or a pull request; each needs an account. This is
paperwork, not engineering, and it is the single highest-leverage thing for
agent reach. puzzle-sheets has an MCP server of its own worth listing too.

### 6. Submit the API to the usual lists

`public-apis` on GitHub, APIs.guru for the OpenAPI document, the Postman public
network. A Show HN and a post to r/chess and the Lichess forum are the human
equivalent.

---

## 3 · Later

### 7. A playable board

Letting the visitor move the pieces and be told whether they are right, instead
of only revealing the answer. It needs legal-move generation in the browser and
handling the opponent's replies. Worth doing once there is evidence people are
using the trainer.

### 8. Look puzzles up in batches

`GET /v1/puzzles?ids=` and the same for solutions, so a client printing a
sheet of puzzles asks once instead of once per puzzle.

### 9. Revisit the rate limit with real data

30/min anonymous was a guess and has never met real traffic. `/v1/usage` will
show whether it is too tight before anyone complains.

---

## Not doing, and why

- **A page per puzzle for search.** Three million thin pages reads as spam.
- **Chess.com's piece artwork.** Proprietary. The Cburnett set is free, looks
  professional, and is already in place with its attribution.
- **Printable puzzle sheets.** That is
  [puzzle-sheets](https://github.com/mauricioulloa/puzzle-sheets), which is
  built on this API. This repository serves puzzles and the filters to find
  them, like `maxPieces`; never layouts.
- **Accounts, saved puzzles, progress tracking.** A different product.
