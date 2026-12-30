# RankLute · 调弦

**Which hybrid search weight keeps your sources in the top k?** Give RankLute a saved RAGFlow response and the chunk you expected. Its Rust CLI finds every best interval across 10,001 keyword weights and shows why a target drops out. A single HTML file lets you replay the trade-offs offline.

[Download the interactive demo](https://github.com/HENGXINMAO/ranklute/raw/refs/heads/main/demo.html) · [Try the CLI](#run-it) · [Coding agent skill](SKILL.md) · [中文说明](#中文说明)

![RankLute showing two missed retrieval targets at 70 percent keyword weight and two separate intervals where all four targets pass](preview.png)

In the [synthetic example](sample.json), four searches share one weight setting. At **70%**, two expected chunks go missing. One loses its place to a pricing article. The other falls below a minimum score. Reducing the keyword weight to **56.16%** brings both back.

Why two green windows? At **53%**, two rivals simultaneously outrank the weekend calendar. That chunk drops to third place even though it qualifies at both 52% and 54%. A coarse parameter sweep could easily miss the hole.

| Keyword weight | Targets in reach | What changed |
| --- | ---: | --- |
| 50.00% through 52.00% | 4 / 4 | All four targets qualify |
| 52.01% through 53.99% | 3 / 4 | Calendar slips below the top two |
| 54.00% through 58.33% | 4 / 4 | Widest winning interval |
| 70.00% | 2 / 4 | Return policy outranked, store locator below threshold |

## Run it

Open [demo.html](demo.html) in a browser for the working example. No server or installation is needed. Drag the marker, click a winning interval or type a precise value in basis points. **Save setting** downloads the current keyword weight. The evidence list stays pinned to the original CLI probe.

To analyze your own results, use stable Rust with Cargo and edition 2024 support. Tested with Rust 1.101.0. The first build fetches the locked dependencies.

```sh
git clone https://github.com/HENGXINMAO/ranklute.git
cd ranklute
cargo test --locked
cargo run --locked -- sample.json --at 7000 --html report.html
cargo run --locked -- sample.json --require-all
```

The first run opens no browser and prints JSON to stdout. Open the new `report.html` yourself. The second run chooses the suggested weight and passes. Add `--at 7000` to the second command to reproduce the failing CI gate.

## Use your own retrieval data

Save a successful response body from RAGFlow's `POST /api/v1/retrieval`. Start with a broad pool, a low retrieval threshold and reranking off so the captured chunks include plausible alternatives. Use **chunk IDs**, not document IDs. Keep private data outside the repository.

```sh
cargo run --locked -- response.json --target guide --k 2 --minimum 0.20 --at 7000
```

For a batch, create one case per target. Paste each complete response under `response` or use the minimal shape below. Multiple targets from one query can be separate cases with different names. Each case carries equal weight.

```json
{
  "cases": [
    {
      "name": "Axle specification",
      "target": "guide",
      "k": 1,
      "minimum": 0.2,
      "response": {
        "code": 0,
        "data": {
          "chunks": [
            { "id": "guide", "term_similarity": 0.97, "vector_similarity": 0.34 },
            { "id": "overview", "term_similarity": 0.40, "vector_similarity": 0.91 }
          ]
        }
      }
    }
  ]
}
```

The input may be a UTF-8 file or `-` for stdin. A leading UTF-8 BOM is accepted. Case names must be unique, and chunk IDs must be unique within a case. Names and IDs must be nonblank, at most 160 bytes and free of control characters. Limits are 16 MiB, 1–100 cases, 50,000 chunks total and k between 1 and 100. Keyword scores must be in [0, 1]. Vector scores and thresholds may be in [−1, 1]. Omitted thresholds default to 0.2.

### Read the result

- `--at 7000` probes 70% keyword and 30% vector weight. One basis point is 0.01%. Without a probe the CLI uses the suggestion, falling back to 5000 when nothing can hit.
- `best_ranges` contains every inclusive interval with the highest hit count. The suggestion is the midpoint of the widest interval, rounded down. Equal widths favor the lower interval. If zero targets ever hit, `best_hits` is zero, every setting ties and `suggested` is null.
- `cases[].bands` describes the target's raw rank and status across the grid. A chunk can be `missing` from the supplied pool, `below` its score threshold, `outside` the top k, or a `hit`. Missing targets remain in the denominator. Expand the capture before trying to tune a missing source.
- `top_at_probe` lists qualifying IDs in rank order, capped at k. Use this to see what displaced a target. JSON and HTML include case names, IDs and target score information. Document bodies and unrelated response fields are discarded. Review identifiers before sharing.
- `--require-all` exits 1 if any target fails **at the probe**. Success exits 0. Invalid input and I/O errors exit 2. HTML creation uses a new filename and refuses to overwrite an existing file.

## How the sweep works

RankLute rounds each input score to millionths using Rust's f64 rounding, then uses integer arithmetic. With keyword weight `w` in basis points, the comparison numerator is

```text
w × term_micros + (10000 − w) × vector_micros
```

A chunk qualifies at or above its minimum. Scores sort descending with lexicographically smaller IDs first on ties. Each rival's score relative to the target is a line. Its order can flip at most once. Binary search locates that first flip, and a difference array reconstructs all ranks with a prefix sum. No sorting per weight is needed. A separate sort returns evidence at the probe.

For G positions and N chunks in a case, the sweep takes O(N log G + G) time. The evidence sort adds O(N log N). This is exact on the stated grid **after quantization**. It does not optimize over continuous weights or predict how a search engine will change its initial candidate pool.

The [test suite](tests.rs) checks 400,040 rank and status decisions against independently sorting every weight for 40 deterministic pools. Other cases cover ties, a single-point solution, inconsistent goals, missing chunks, invalid inputs and safe HTML embedding. [CLI tests](command.rs) exercise piped input, exit codes, raw responses, file protection and byte-for-byte demo regeneration.

## 中文说明

RankLute 把混合检索的两路信号比作琴弦。输入一批查询的召回结果，指定每条查询必须找到的片段和排名上限，工具会算出能同时满足最多要求的全部权重区间。打开 `demo.html`，从 70% 切到 56.16%，再试试 53%，可以看到不同资料怎样相互挤出前几名。

只回放已有候选，无法找回从未进入候选池的内容。示例数据为虚构，正式调整参数前请用独立查询集和实际检索服务复核。

## Scope and credit

An independent Rust implementation of the **fixed-pool hybrid scoring and top-k filtering step** informed by [RAGFlow's v1.1.0 retrieval API](https://ragflow.io/docs/v1.1.0/http_api_reference) and [search guidance](https://ragflow.io/docs/v1.1.0/search_faq). Reference project [infiniflow/ragflow at 2fcb20a](https://github.com/infiniflow/ragflow/tree/2fcb20a1fc61f3d4d4ea98eee206e936562f1086) is [Apache-2.0](https://github.com/infiniflow/ragflow/blob/2fcb20a1fc61f3d4d4ea98eee206e936562f1086/LICENSE).

The interval solver, tie policy, visualization and fixtures are original. No upstream code, assets or sample records are included. No official affiliation. RankLute does not query an index, generate embeddings, run a reranker, apply document boosts, reproduce server ordering exactly or change live settings. The demo uses synthetic responses and was tested without a running RAGFlow instance.

[MIT](LICENSE) © 2026 HENGXINMAO.
