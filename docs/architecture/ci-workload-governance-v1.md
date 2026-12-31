# CI Workload Governance v1

## 分类、placement与规范覆盖

ci/workloads.toml 是小型versioned registry；class、family、acquisition/affinity group、dependency profile
描述要求，placement才指定shard与native scheduler。支持shared-acquisition、
general-runtime；默认ordinary无需逐node注册。当前profile core不安装Arrow。新依赖/affinity在入域前review，
没有placement就actionable fail，不能自动装包/改workflow/遗漏测试。

普通pytest通过pytest.ini注册ci_workload marker，不改变discovery/addopts/selection。例如：

```python
@pytest.mark.ci_workload("shared-acquisition", family="conformance")
def test_new_conformance_case():
    ...
```

module/function/parameter marks全部参与；完全相同声明只形成一个effective requirement，任意矛盾拒绝，
不是nearest/last-wins。
新family只需注册要求与placement，不往runner加Phase-number分支。

full U从所有collected items独立产生，再解析要求；registry不是U。coverage v2以compact descriptor
table/indices绑定policy/placement identity、full collection、actual selection与setup/call/teardown。
每worker必须一致；逐runtime非空disjoint union=U；failed/skipped/missing prerequisite不能被报告掩盖。
v1只作历史，不允许宽松fallback。coverage仍≤8MiB，所有旧semantic node IDs/断言保持。

| shard | requirement | scheduler |
| --- | --- | --- |
| shared-acquisition | conformance family／named group | loadfile |
| general-runtime-1 | general-runtime / default 的一份（拆法见下段） | loadfile |
| general-runtime-2 | general-runtime / default 的一份（拆法见下段） | loadfile |
| general-runtime-3 | general-runtime / default 的一份（拆法见下段） | loadfile |
| general-runtime-4 | general-runtime / default 的一份（拆法见下段） | loadfile |
| general-runtime-5 | general-runtime / default 的一份（拆法见下段） | loadfile |

placement以`shards`列出目标；列出多个shard时，可选的`whole_files`（经review的现有`tests/test_*.py`，非空、不重复，
只用于多shard）按列出顺序轮流各占一个shard（第j个到`shards[j % n]`），整文件的module fixture只建一次；该需求的
其余节点按排序顺序逐个发往当前节点最少的目标shard（并列取列在前者），没有whole file且这些shard不收别的placement时，即第i个到`shards[i % n]`。
列表只收CI health显示在多个分片重复setup的文件；平衡按节点数，不按秒数，所以调用很重的whole file会让所在分片偏重。
不在列表中的文件仍可分在多个job，每个job内仍按loadfile；有acquisition group的需求只能有一个shard，
旧单值`shard`字段拒绝。改`whole_files`即改policy身份，health把前后样本作为policy差异呈现。

托管CI每job资源选择≤4workers，无嵌套池。compiler/package/runtime/targets/qualified不needs任何job（compiler与targets在拓扑5与6曾只为排队顺序needs原生job，PL.146移除，见拓扑6一段）。
每次push与pull request的纯job共34个realized jobs（CPython 3.12、3.13、3.14各一个
`Compiler` job（lock/Ruff/双Pyright、generated、golden与独立full collection）、一个`Package` job（installed smoke、interop、Arrow readiness与
installed product）、七个runtime分片与一个completion job，加两个target job与target aggregate，PL.50 Q2 A；再加`Qualified 3.13`，PL.108）；
每个Python的三个Windows分片自拓扑5起在独立的Windows workflow中（下表）。
保留三个Python completion contexts与strict target aggregate：completion needs该Python的Compiler、Package与runtime jobs，两个checks job都成功
才把checks status记为success。拓扑6的run同时启动39个job（30个纯job与9个原生Rust job），在账户的40个并发托管job之内（2026-11-30三个PR run重叠时实测
同时运行的上限为40）；runtime分片数上限`MAX_RUNTIME_SHARDS`为7即由此而来，再加job会排队而不是缩短wall time（拓扑4的实测见下文）。
plan与emission两个portability family因此合用一个load分片：六个standalone节点在4个worker上两轮跑完，仍短于最长的general-runtime分片。
aggregate必须等三个completion：它的verdict要求三者与两个target都成功，health还要读三份completion summary；它自身约1分钟。
共享lock/Ruff、双Pyright/generated/golden/installed和pins不变；
两个Pyright gate各以`--threads 4`运行，仍是两个独立权威。
小Arrow实验是三个Package jobs中的required隔离step，core全量测试不靠缺依赖skip。

| job | runner | 范围 | coverage/health |
| --- | --- | --- | --- |
| Windows 3.12 / 3.13 / 3.14 | 自拓扑5起在`.github/workflows/windows.yml`：每日在`main`的head上运行，并以`workflow_dispatch`在每个发布提交上运行；windows-latest；确切setup-python补丁pin：3.13、3.14与Linux同为3.13.15、3.14.10，3.12安全补丁无Windows构建，固定为最后一个有Windows构建的3.12.10 | parser、semantic、ir、plan、sql、project、cli、results八个area的`tests/test_<area>_*.py`，加SQLite文件路由的`tests/test_execution_api_sqlite_file.py`（原生格在此断言路由自身的拒绝后跳过，PL.59）；每个Python分成三个分片：`sql-a-f-and-areas`（`tests/test_sql_[a-f]*.py`、parser、ir、plan、project、cli、results六个area与SQLite文件路由）、`sql-g-and-semantic`（`tests/test_sql_g*.py`与semantic area，使三片本地时长相近）、`sql-h-z`（`tests/test_sql_[!a-g]*.py`），未知分片名直接失败；各`-n 4 --dist=worksteal`，按测试而不按文件发放，因为`tests/test_sql_grouped.py`一个文件约占这些area三分之一的时间，loadfile下它独占一个worker，是此前Windows job时长的下限；`tests/test_ci_workflow.py`展开三组glob，证明每个文件恰在一个分片，任何`test_sql_`新文件也恰落入一个；无extra的installed wheel smoke每个Python只在`sql-g-and-semantic`分片跑一次 | 不进exact v2 coverage、partition health与health成本：它们不在per-push的run中；`scripts/publish_release.py`要求发布提交上恰有该workflow的一个dispatch run，attempt 1，19个job（这九个与下文拓扑6移入的九个原生3.13 job及其自己的Linux wheel job）全部success，且该提交上该workflow的每个run（含每日run）都已完成、success、attempt 1；此行的3.12与job数由下文拓扑7、拓扑8两段取代 |
| Qualified 3.13 | ubuntu-latest，`actions/setup-python` 安装 CPython 3.13.13（与集成主机相同的补丁版本），`UV_PYTHON` 指向该解释器。Python 的 `sqlite3` 动态加载单独构建的 [SQLite 测试库](../development.md#sqlite-target-validation)，执行路由和作业存储使用 `native_wheel_linux` 提供的 wheel 内置库。两份库都须匹配锁定的版本、源码标识和全部编译选项。 | 一个带`arrow` extra的locked环境：应用存储类或SQLite类的全部测试文件，`--pietto-storage-class=qualified --pietto-sqlite-class=qualified`，`-n 4 --dist=loadfile`；测试前`scripts/ci_validation.py check-qualified`核对补丁、临时根上的存储profile与`sqlite_file`路由的构建，开发依赖已包含锁定版本的 DuckDB，检查 `qualified.xml` 时拒绝任何跳过或失败，四个 DuckDB 测试函数都必须有通过的用例，且每个文件至少另有一个通过的用例；然后Phase70联合验收的`param_r2`形状在PostgreSQL 18.7上跑`postgres_rows`与`postgres_adbc`（镜像按pins文件的digest拉取），checker只答MATCHED | 不进exact v2 coverage与partition health；health成本把它记为必需job与独立路径；结果只是Gate 3证据 |

Windows分片不needs其他job，也不被needs；失败即该Windows run失败：每日run的失败是`main`的head上的失败，发布提交上的失败阻止发布，二者都像natural CI失败一样保留并在child提交中修复，不重新dispatch。POSIX专属测试以自身的skipif/importorskip跳过，
不另设选择清单；job、execution（上述SQLite文件路由测试除外）、harness、ci、release、repo与其余文件只在Linux运行。`.gitattributes`
的`* text=auto eol=lf`让Windows checkout保持与Linux相同的LF字节。此前的run没有这两个job，成本不完整，
history曾在有三次含Windows job的run之前保持INSUFFICIENT_EVIDENCE；拓扑5起Windows job不在per-push的run中，此句由下文拓扑5一段取代。
加入3.14同理：没有3.14九个job的run不再通过health校验，history在有三次含3.14的run之前保持
INSUFFICIENT_EVIDENCE。加入`Qualified 3.13`也一样：之前的run缺这个job，成本不完整，history在有三次含它的run之前保持
INSUFFICIENT_EVIDENCE。
集成主机的权威validator至多20workers（`PYTEST_MAX_RESOURCE_WORKERS`；显式worker数绕过该上限与内存估算，须经批准，
现行常设为显式20（owner 2026-11-10要求试用20、至多24，lead实测后采用，D77.17），见[开发文档](../development.md#validation-tiers)）。改动上述任一上限都需单独授权。

loadfile的发放顺序由`tests/conftest.py`的`pytest_xdist_make_scheduler`决定，覆盖本地validator与各loadfile分片：
文件单元与stock loadfile相同（`tests/conftest.py`的`PER_TEST_FILES`例外：所列文件的每个测试各是一个单元，分到不同worker；现只列`tests/test_harness_validation_runner_receiver.py`，其25个测试多数克隆仓库（每个至多25 s），0.2.4 wheel上合计约270 s，作为一个单元时独占suite的墙钟，依owner 2026-12-10批准的Gate 2提速而设，[PL.156](../decisions.md)），只先发registry中经review的`[[file_costs]]`估计（一次完整本地session里该文件
setup/call/teardown秒数之和）最大的单元，未估计文件保持xdist按测试数的顺序；仍有未完成已估计文件的worker
补充最小单元，避免重文件排在单节点长尾之后。
估计只改变顺序，不选择、放置、跳过、重试或限时测试；路径必须是
现有`tests/test_*.py`，畸形或重复即拒绝。health只能建议review，估计只经普通reviewed commit维护。
拓扑版本为3（owner 2026-12-03要求进一步拆分并行，缩短CI时长，[PL.128](../decisions.md)）：general-runtime拆成五份、两个portability分片合一后的分区ID与历史不同，health把这一差异作为拓扑差异呈现，不与旧分区数值硬比。
拆分前的run没有`Compiler`、`Package`与Windows分片这些job名，成本不完整，history在有三次新拓扑的run之前保持INSUFFICIENT_EVIDENCE。
拓扑版本为4（PL.121 (2)，Phase90 L1）：第四个completion context `3.13-native`，即在3.13的locked环境上以`--no-deps --reinstall`装入
`Native / wheel linux-x86_64`构建的原生wheel，复用上表七个placement ID（`Native 3.13 / <分片>`），同一个U：没有只属于原生的family或分片，
原生见证是各owner里按已装实现（`pietto._dispatch.implementation()`）分支的普通测试，不另设marker或能力。`ci_validation.py collect|run`只在已装实现与context一致时运行
（`3.13-native`要求`pietto._dispatch.implementation() == "native"`，其余context要求`"python"`）；`Native 3.13 / package`
（needs该wheel）做独立full collection与3.13 `Package`的installed检查（`package_smoke.py --native-wheel`），`Native 3.13`
（needs package与七个分片）按本节规则核对其disjoint union=U并写第四份runtime summary，aggregate needs它。另有不进coverage的原生Rust job：
`Native / Rust checks`（fmt、clippy `-D warnings`（L3起带wheel的feature）、Windows专有代码的clippy、`pietto-cli-core`的`portable_paths`、L3起DuckDB feature的两个测试目标与`pietto-execution`的DuckDB单元测试、vendored duckdb的`--check`（在`scripts/crate_graph.py`之前：冷的cargo home缺它的索引条目）、`scripts/crate_graph.py`、四张生成表的`--check`）、三个非x86-64平台的`Native / wheel <平台>`与四个
`Native / tests <平台>`（`cargo test --workspace`，L3起`opt-level` 1，不等wheel），runner为钉住的`ubuntu-24.04`、`ubuntu-24.04-arm`、`macos-15`、
`windows-2025`（编译器进入捆绑SQLite的身份）；它们缓存构建目录（`actions/cache`，键为`rust-toolchain.toml`与`rust/Cargo.lock`的哈希，加上构建之前一步对`rust/`求的哈希（那时还没有`rust/target`：缓存的post步在构建之后再求一次键，那时对`rust/`求hashFiles会在测试留在`rust/target`下的条目上失败）；未命中时取同一job与runner同一把锁最近的一份，再不然任一把锁最近的一份；拓扑6起精确命中时把`rust/`的文件日期改回旧时刻，见拓扑6一段）。四个平台的wheel job都在本平台wheel上跑in-tree A/B（`tests/_pietto_harness_conformance_ab.py --ci-subset`，Windows不含lsp格；L3起smoke环境装`execute-duckdb` extra，Windows以外含exec格）。
共61个realized job，48个想在t=0启动，超过40的部分排队；health成本把原生completion链（Linux wheel、package与分片之最、completion）
记为一条依赖路径，其余原生job各为独立路径。workflow汇总的上限随四份runtime summary变为5MiB。之前的run缺这些job，history在有三次
拓扑4的run之前保持INSUFFICIENT_EVIDENCE。
拓扑版本为5（owner 2026-12-05，[PL.140](../decisions.md)，即本治理要求的单独拓扑授权）：L1的两次natural CI实测21.4分钟（run 47482566952，
三个Windows `sql-a-f-and-areas`分片提前失败而早早让出位置）与20.75分钟（run 47486947402，61个job全绿），超过PL.138 (5)的20分钟线。
原因是排队而不是容量：48个job想在t=0启动而并发约40，原生3.13 job在Linux wheel结束时才入队，排在t=0的等待者之后，又排队1.2–5.8分钟（47486947402）与1.7–5.2分钟
（47482566952）；47486947402的关键路径：wheel 0.55，排队到6.4，`Native 3.13 / general-runtime-3` 12.4，`Native 3.13` 1.0，aggregate 0.9；`cargo test`
各job只要0.7–1.6分钟，再加分片只会加长队列。两处改动：(1) 九个Windows job（三个Python各三个分片，job名、步骤、pin与分片不变）离开每次push
与pull request，移入`.github/workflows/windows.yml`，每日在`main`的head上运行，并以`workflow_dispatch`在发布提交上运行（上表）；per-push的
natural CI为52个job。(2) 三个`Compiler`与两个target job needs `Native / wheel linux-x86_64`与`Native / Rust checks`，`if: ${{ !cancelled() }}`，
不论其结果，只为排队顺序：原生3.13 job在wheel结束时入队，排在这5个之前。(2)的前提是Linux wheel比Rust checks早约1分钟或更多结束（L1时
0.55–0.8对1.73–1.8分钟）；wheel与之同时或更晚结束时，52个job的布局里门控不再有收益；在61个job的布局里，wheel比之更晚结束时门控还更差。每次landing的natural CI重新测量wheel与Rust
checks的结束时间和原生3.13 job的起跑时间，由它决定门控是否保留：前提不再成立时，lead在repair child中移除门控并报告owner（L2之后由PL.146移除，见拓扑6一段）。health成本：
这5个job的路径以wheel与Rust checks之较晚者开头（门控移除后从run开始）；Windows job不再是必需job，也不进成本。之前的run多九个Windows job，成本不完整，history在有
三次拓扑5的run之前保持INSUFFICIENT_EVIDENCE。预期wall：一个FIFO排队模型（40个位置，抽取6次拓扑3绿run、两次L1 run与rehearsal 47475658159的
实测时长）给出均值18.9、p90 19.9，8%超过20分钟（拓扑4为23.1、p90 25.9，96%）；它系统性偏高：拓扑3高0.4（18.1对实测均值17.7），按两次L1
run各自实测时长回放高1.3与1.35（22.7对21.4，22.1对20.75）。同样回放到拓扑5，两次L1 run都是18.2分钟。模型、回放脚本与数据是lead在Git之外的
工作记录（w82）。
拓扑版本为6（owner 2026-12-06，[PL.145](../decisions.md)，即SW-19，本治理要求的单独拓扑授权，与PL.140 (2)、PL.138 (5)的答复同类）：L2起Linux wheel要重编crate链（约8分钟），原生3.13链
（wheel、package与七个分片之最、completion、aggregate）使每次push的投影约26分钟。三处改动：(1) 原生3.13 context的九个job（七个分片、
package与completion，job名、步骤、pin与分片不变）离开每次push与pull request，移入`.github/workflows/windows.yml`，等该workflow自己的
`Native / wheel linux-x86_64`：它与`ci.yml`的同名job到smoke为止逐字相同，最后一步上传wheel而不跑A/B（分片上的parity harness做同一比较）。
发布提交上的那次dispatch run因此有19个job，`scripts/publish_release.py`的Windows规则照旧适用。per-push的natural CI为43个job；aggregate不再
needs原生completion，workflow health只读三个Python的summary（上限4MiB）；`3.13-native`仍是completion context，只在`windows.yml`里核对。
代价：原生的完整Python套件（原生wheel上跑全部测试）发现的问题至多晚一天。(2) 每个原生缓存步精确命中时把`rust/`（`rust/target`除外）
的文件日期改为2000-01-01（lane l3ci的手段viii）：cargo按文件日期判断path crate是否要重编，checkout使每个文件都是新的；精确命中说明
`rust/`与存缓存时逐字节相同，旧日期为真，于是只有build script读`src/pietto`的`pietto-native`重编；部分命中或未命中时不动。
(3) Linux wheel job在smoke之后重新跑in-tree A/B，与另三个平台相同。health成本：原生completion链不再是路径；之前的run多九个原生3.13
job，成本不完整，history在有三次拓扑6的run之前保持INSUFFICIENT_EVIDENCE。预期wall（同一模型，L2的原生job时长在runner实测前是估计）：
改`rust/`的push p50 19.0，3%超过20分钟，由`Native / tests macos-arm64`的估计19分钟定（乘1.2即22.8）；不改`rust/`的push p50 18.1，
2%超过20分钟，由纯路径定；门控与job 2的A/B各自对两者的影响都在0.1分钟以内。门控按PL.140的规则由L2的natural CI决定，lead在repair child中移除（[PL.146](../decisions.md)，lead）：run 47622727457（43个job全绿，18.0分钟）实测
`Native / Rust checks` 07:24:42–07:36:00、`Native / wheel linux-x86_64` 07:24:43–07:36:38，wheel晚38秒结束，而不是早约1分钟或更多；不改`rust/`的
rehearsal 47615850056为2.7对3.1分钟，也是wheel更晚；拓扑6起per-push没有原生3.13 job，门控无可排序，只让这5个job在07:36:40才起跑。
移除后三个`Compiler`与两个target job恢复PL.140之前的写法，不needs任何job，run同时启动39个job；health成本中它们的路径从run开始，
`Native / Rust checks`自成一条路径。拓扑版本仍为6：拓扑版本标记分区或job集合的变化（之前的run分区不同或成本不完整），而43个job、分区、
coverage与health的job清单都不变，history的成本仍完整可比。估计（不是实测）：按47622727457各job的实测时长回放，这5个job与其余job同时起跑，
wall仍为18.0分钟，由`Runtime 3.12 / general-runtime-2`、`Python 3.12`与aggregate定，同时运行至多39个job；这5个job在run开始后4.7分钟内结束（实测为16.6分钟），
距aggregate起跑的余量由0.6分钟变为约12.5分钟。
L3起拓扑仍为6，job数不变：重的差分测试随L3进入，四个`Native / tests <平台>`以`opt-level` 1构建而不拆分（每平台拆成三组会使同时想起跑的job超过约40个并发，缓存涨到约三倍，超过仓库10GB的上限）。lanes预测改`rust/`的push为23–30分钟（L3第一次冷跑45分钟，由macOS的测试定）；owner接受这类push超过20分钟，等L5实测合并后的拓扑（SW-05）再定，其余push预计靠手段viii守在约20分钟，待L3之后第一次不改`rust/`的push实测（owner 2026-12-07，[PL.148](../decisions.md) (3)，即本治理要求的单独拓扑授权）。

拓扑版本为7（SW-05，[PL.153](../decisions.md) (4)，本治理要求的单独拓扑授权）：切换后构建后端是maturin，`uv sync --locked`会在每个job里编译`rust/`，而Python实现已删除，不再有纯安装。(1) 两个Python的`Compiler`、`Package`、六个分片，`Qualified 3.13`与两个target job（共19个）needs `Native / wheel linux-x86_64`：该job在smoke之后把wheel上传为本run的artifact（保留1天）；这19个job与两个completion、aggregate都下载它，`uv sync --locked --no-install-project`之后以`uv pip install --no-deps`装入，再设`UV_NO_SYNC=1`，从不构建项目；`Native / parser oracle and paths`只装locked环境。`Package`与`Qualified 3.13`以`package_smoke.py --native-wheel`检查并smoke这一wheel（必需文件即树里`src/pietto`的胶水），纯wheel与sdist退役（SW-03只出wheel）；target conformance以`--wheel`装同一wheel。(2) A/B在自己的job `Native / A/B linux-x86_64`（needs Linux wheel）：CPython 3.13.13的干净环境装wheel，在CI子集上对照0.2.3的存储结果（[PL.150](../decisions.md) (1)），并把本run的结果上传；其余三个平台各有一个`Native / A/B <平台>`，needs它与三个平台的wheel job，各在自己的3.13.13环境里以`--against`读本run的Linux结果（对照它时，平台差异要lead的`linux~platform`登记行；`sqlite_file`只接纳Linux x86-64，别的平台上它的会话格按设计在打开文件前拒绝每个调用（`PIE-R2002` `SQLITE_BUILD`），比较要的正是这一拒绝而不是Linux的结果，不要登记行，其余部分照常比较；这是lead依[PL.138](../decisions.md) (8)的裁定）。各平台的oracle：Linux x86-64是0.2.3的存储结果，`linux-aarch64`是本run的Linux结果，macOS与Windows是同一runner上的0.2.3：0.2.3在这两个平台上自己的输出本就不同于Linux（Windows上stderr的CRLF、反斜杠路径与重定向流的ANSI代码页，macOS上不受支持的批量输出），以Linux的结果判会把它当成原生的缺陷。这是lead依[PL.153](../decisions.md) (4)的裁定：每个平台以参考版本在该平台上自己的行为来判，仍逐字节，代价是一次安装与CI子集多跑一遍。这两个平台的job按sha256从包索引取`rust-release.yml`的installs job所取的两个文件（0.2.3的纯wheel与它唯一的运行时依赖），装进第二个干净的3.13.13环境（`--reference`）：0.2.3先在CI子集中exec格以外的格上（它不装execute-duckdb extra）对照本run的Linux结果，只报告它自己的平台差异，从不算失败；原生wheel再对照0.2.3在该runner上的结果，macOS的exec格仍对照Linux的结果；一格若有`anchor~current`登记行点名，它与0.2.3的差异是登记已批准的相对参考版本的改变，不算失败（只掩码身份帧的行除外：这里身份帧本就不要行而掩码）。(3) 原生3.13 context退役：两个context都装原生wheel；`windows.yml`的原生3.13部分删除，改由`Windows / wheel`每次run构建并smoke一个Windows wheel，六个Windows job needs它并装入；发布提交上的dispatch run因此有7个job（`WINDOWS_JOBS`）。(4) smoke以`_native.code_identity()`对照marker，不再经`_dispatch`（[native validation](../development.md#native-validation)）。(5) 两个`Package`的已安装结果产品运行（completion消费的product报告）与aggregate的Phase67 consumer replay随其对象（已删除的私有模块）退役，见证是crate测试与语料（[PL.148](../decisions.md) (1)）；coverage报告的inputs以`rust/`在HEAD的Git tree id与`rust/Cargo.lock`绑定产品源码，`rust/`与HEAD不同（tracked改动或未忽略的untracked文件）即无身份。(7) `process-portability`分片退役：它的两个文件`tests/test_harness_{plan,sql_emission}_portability.py`在模块级导入已删除的`pietto._project`，余下函数由crate测试见证，两个standalone函数已在L5的harness改动中删除（[PL.150](../decisions.md) (4)），分片在L5上必然为空，而空分区即拒绝；registry随之去掉`[[legacy_files]]`、`[[legacy_nodes]]`与`load`调度，两个Python各少一个runtime job，receiver的远程分区只剩shared-acquisition。(8) 原生job照lane ciperf实测的形状拆分，并带两层构建缓存（不用sccache-GHA：暖push更慢，还会静默丢写入）：`Native / Rust checks`拆成`Native / Rust lint`（fmt、两次clippy、vendored duckdb与native notices的`--check`、`scripts/crate_graph.py`）、`Native / DuckDB tests`（`opt-level` 1）与`Native / parser oracle and paths`（`portable_paths`、两张生成表的`--check`、parser oracle）；每个平台的`cargo test`拆成三个分片`Native / tests <平台> exec|execution|rest`（`-p pietto-exec`，linux-x86_64上另跑PostgreSQL ADBC的scripted用例；`-p pietto-execution`；其余crate）；另三个平台的wheel在t=0起建并上传为本run的artifact，只有比较等Linux的A/B。每个构建job有两层缓存（`.github/actions/rust-cache`）：第三方层的key是job的缓存名（它命名job的构建：cargo命令、feature或profile一变就换名）、OS、架构、月份与`rust-toolchain.toml`、`rust/Cargo.lock`、`rust/Cargo.toml`、`rust/.cargo/config.toml`、`rust/vendor/**`的哈希，未命中时取本月最近的一份，每个key只存一次；Pietto层（`rust/target`下自家crate的构建目录）的key在其上加`rust/`在HEAD的Git tree id，未命中时取同一第三方key最近的一份，再不然本月任一份。key从不决定新旧：恢复后`scripts/ci_rust_cache.py`把与持有其crate的那一层的清单（存时的`git ls-files --stage`）相同的`rust/`文件改回2000-01-01（`rust/vendor/`按第三方层，其余按Pietto层），再删去path crate（`rust/crates/`、`rust/vendor/`）中dep-info所列文件比它新或已不存在的构建目录与build script的运行目录：本run用到的cargo本就重编（不做增量），没用到的则不会在源码改了之后回到构建里被当成Fresh。月份让第三方层每月冷建一次，Cargo.lock或工具链变更留下的旧产物至多留一个月。只有push（`main`，或`rust-ci/**`上的演练）保存，pull request只恢复；`windows.yml`的`Windows / wheel`只恢复同名的Windows层；发布workflow与Gate 2的wheel从不经缓存。ciperf在L3的树上实测：冷push 55.0分钟，只改最底层crate的push 29.7，不改`rust/`的10.7。per-push是45个job：t=0起跑19个原生job，Linux wheel结束后19个Python job与Linux A/B入队，三个平台的wheel与Linux A/B都结束后另三个A/B，同时运行至多38个；health成本中平台A/B的路径以Linux A/B与三个平台wheel之较晚者开头，lint、DuckDB、parser oracle与十二个测试分片各自成一条路径。`Native / wheel linux-x86_64`照`rust-release.yml`的做法，在同一个按digest钉死的`manylinux_2_28`镜像里以发布配方`tools/native/release/build-manylinux.sh`构建（PL.138 (8)）：捆绑SQLite的身份含编译器，runner上maturin建的wheel不是合格构建，`Qualified 3.13`的预检会拒绝它，Linux A/B也会多出两格未登记的差异；装这个wheel的Python job因此也跑合格构建。它的缓存名带镜像（cargo的指纹不含C/C++编译器），恢复的构建目录挂进容器当目标目录、构建后交还runner的用户再保存，`SOURCE_DATE_EPOCH`取固定值而不取提交时间（cc的build script随它重跑，否则每次push都要重编DuckDB与SQLite）。(6) 0.2.4要求CPython 3.13（owner 2026-12-08，SW-28 (b)，[PL.149](../decisions.md) (2)）：3.12的`Compiler`、`Package`、七个分片、completion与三个Windows分片退役，`--common`的门移到`Compiler 3.13`，`PYTHONS`与解释器域只有3.13、3.14（运行器上的`python3.12`不再进域）。拓扑版本为7：job依赖与所装实现都变了，之前的run成本不可比，history在有三次拓扑7的run之前保持INSUFFICIENT_EVIDENCE。

拓扑版本为8（lane cispeed；owner 2026-12-11的SW-19 = B，[PL.158](../decisions.md) (1)，与2026-12-12的M1，[PL.160](../decisions.md)，本治理要求的单独拓扑授权）：拓扑7上改`rust/`的push为35–38分钟（PC 35.4、FIX025 36.1、PC2 37.8），关键路径是macOS的job：其runner（Apple M1 (Virtual)，3个vCPU、7 GB，构建期不换页）编同一crate比Linux x86-64慢2.1–2.6倍，rustc 1.100.0稳定版没有并行前端，拆分片也分摊不了每片都要编的crate链。(1) macOS的测试分片、wheel与A/B移出per-push，进`windows.yml`（每天在`main`的头上跑，dispatch在发布提交上跑，发布脚本要它全绿）：每个都是`ci.yml`同名job的拷贝，只有matrix只含`macos-arm64`；macOS的A/B读本run的Linux结果，所以`windows.yml`另有`Native / wheel linux-x86_64`与`Native / A/B linux-x86_64`的拷贝。两个workflow的原生平台合起来正是发布的四个；macOS的回归至多晚一天发现。(2) 除pull request外每个run都保存缓存：push，与`windows.yml`的每日和dispatch run（从此只有它们构建macOS），构建的都是已推送的代码；`windows.yml`的每个构建job都以保存结束，`Windows / wheel`也是。(3) `scripts/ci_rust_cache.py`删去陈旧构建之后，把留下的每个Pietto构建的全部文件以同一时刻改为现在：cargo也重编依赖的构建比自己新的crate，而被逐出的第三方层由下一次push重存，那次push命中的Pietto层不会再存，此后每个run都会重编该job的全部Pietto crate，直到`rust/`改变（lane cispeed实测：`b16e2234c`之后每次push有四个job如此，Linux wheel在内，Python job因此晚起约11分钟）；留下的构建所列文件更旧（已改回，或构建已删），其下同一key的第三方构建更旧，本run里cargo新编的构建更新，依赖它的仍重编。(4) `pietto-jobs`自成测试分片`jobs`，每个平台四个分片：在rest分片里，它的链（`pietto-exec`、`pietto-jobs`、其单元测试）收尾Linux x86-64的构建，只在Linux上重的`workspace_oracle`与其单元测试收尾测试，lane cispeed的演练里rest要29.0分钟，其余分片至多22.2。它与exec、execution分片一样按自己的包选择构建，所以它的依赖不带只有其他crate的dev-dependency才打开的测试接缝feature；rest去掉`pietto-jobs`后，其余每个crate的feature不变（lane cispeed以`cargo tree`逐个比对）。(5) 每个测试分片由`scripts/ci_rust_tests.py`先构建一次（`cargo test --no-run`），再把最慢的测试二进制（matrix的`--alone`）各放进一个`cargo test`，与分片其余的测试目标、单元测试和文档测试并行跑（lane cispeed：`cargo test`逐个跑二进制，分片的测试阶段原是各二进制之和）；每个`cargo test`带分片同一个包选择，cargo解析同样的feature、不再构建，构建报出的每个测试目标恰好跑一次，之后新加的也在内；选择里有`test = false`或`doctest = false`的库即拒绝（`--lib`与`--doc`会覆盖它），`pietto-native`的库正是`test = false`，它没有测试，所以`rest`不选它，它的构建只在wheel job里。`rest`的选择从此不含`pietto-jobs`与`pietto-native`，缓存名随之换成`tests-rest-2`。(6) 保存缓存的run在job结束时再查一次它命中的第三方层（`lookup-only`）：GitHub按最近使用先淘汰，而一个run的job都在头几分钟里恢复，旧Pietto层与第三方层的使用时刻交错，超过仓库10 GB时淘汰会带走第三方层（lane cispeed实测：缓存在上限上，`b16e2234c`只改一个Python测试的push有4个第三方层冷建，Linux wheel 26.0分钟，整轮30.8）；结束时再查一次，淘汰先取被取代的Pietto层。per-push是43个job：t=0起跑18个原生job，Linux wheel结束后19个Python job与Linux A/B入队，同时运行至多37个；`windows.yml`有15个job（`WINDOWS_JOBS`）。演练实测（lane cispeed，分支`rust-ci/cispeed-r3`，Pietto层只在`main`存）：改`pietto-syntax`一行的push（run 48967753442）20.6分钟，第三方层全部命中，最慢`Native / tests linux-aarch64 jobs` 20.6（构建14.1、测试6.2）、`Native / A/B windows-x86_64` 20.1（等16.5分钟的`Native / wheel windows-x86_64`）、`Native / tests windows-x86_64 execution` 18.0，Python job在第10.0–14.1分钟；jobs与rest分片没有Pietto层，重编了全部Pietto crate，是这两种分片的上界。`rust/`同`main`的push（run 48965331933）25.0分钟：`rest`与`jobs`两个新缓存名的第三方层冷建（`Native / tests linux-x86_64 jobs` 24.9），落地后`main`上的第一次push同样冷建一次；其余job都在11.6分钟内结束。估计（不是实测）：改更低的crate（`pietto-ast`、`pietto-semantic`或`pietto-project-core`）时，exec、execution与wheel的链前多`project-core`、`qbir`、`plan`，按该run的timings多1.7–3.3分钟，约21–23分钟；不改`rust/`的push约11–12分钟，由Linux wheel与其后的Python job定。拓扑版本为8：per-push的job集合变了，history在有三次拓扑8的run之前保持INSUFFICIENT_EVIDENCE。

### Windows 与 Linux ARM 的任务调度

按 [2026-12-28 的授权](../decisions.md#independent-platform-comparisons-and-windows-sql-scheduling-2026-12-28)，
`ci.yml` 将 Windows x86-64 和 Linux ARM64 的 wheel 与比对分别列为独立任务。
各自的比对只等本平台 wheel 和本次 Linux x86-64 的比对结果。两平台共用构建和比对步骤，
构建失败仍使整轮失败。每次推送仍有 43 项检查，分区及实际任务集合不变，沿用拓扑版本 8。
`run_cost` 按当前依赖计算每个平台各自的最长路径。历史记录的实际时长和任务时长总和仍来自原始运行。

`windows.yml` 的 Python 3.13 和 3.14 各自保留三个分片，每个分片四个进程。
只有 `sql-h-z` 和 [`sql-a-f-and-areas`](../decisions.md#windows-output-cases-and-arm-checks-2026-12-28)
的 `worksteal` 任务调整首次分配。xdist 核对每个进程收集的测试完全一致后，
`tests/conftest.py` 按进程数轮流分配相邻测试，后续仍由 xdist 动态调度。
测试清单、跳过条件、安装检查和其他分片保持不变。历史耗时只用于评估改动。

Linux ARM64 和 macOS ARM64 完成原有 wheel 比对后，在独立环境中安装同一 wheel，
再运行 [平台示例](../../ci/arm-wheel-tests.txt)。这些普通测试不依赖外部服务器或系统 SQLite 版本。
Linux ARM64 还在 `jobs` 分片保存构建缓存后运行独立工具的 MCP 和导入命令测试。
这些补充检查不改变主套件分区、覆盖率统计、发布流程及平台支持范围。

## managed locality与观察

同primary/runtime-domain、assurance purpose、group、child interpreter/seed/mode、input identity只允许
一次canonical managed-store production，并且在approved shard。memo/重复读取不重复计数；另一个primary
runtime及明确standalone/forward/reverse/native目的不是重复；synthetic unit stores不计数。owner shard
至多有一个独立cell manifest，production必须等于它的cells，没有manifest就不得有production。所有worker
必须提交完整observer状态；未观测是unknown，不是零。唯一的managed store（差分helper以`acquisition()`
创建的run-owned store）与它的passive observer已随compiler-differential族在`0.2.4`退役：现在没有测试
产生managed cell，observer事件恒为空，owner shard既无manifest也无production；上面的规则仍由
`scripts/ci_workloads.py`执行，留给以后接入observer的族。

## advisory health、历史与信任

partition与runtime health v1每份≤1MiB；workflow汇总逐字包含各runtime的summary，上限是它们的上限之和
再加1MiB（拓扑4共5MiB，拓扑6起三份summary共4MiB）。30日retention，独立于coverage/receipts。包含context、policy/topology、patch、
实际可用child-domain、runner image/OS/arch、worker数、node/group counts、scheduler、elapsed/startup、
worker phase sums/finish spread、bounded slow nodes/groups、managed production与完整性。可选CPU/memory缺失为null。
phase时长包含等待/child/preparation，不当CPU；finish spread只筛查，必须同时呈现粒度和任务数。

初始thresholds在registry可审查配置：longest/median>1.25 WATCH、>1.50 review候选；finish-spread/elapsed>0.30；
startup/elapsed>0.25；单node>partition0.40且>60s；可比critical path增长>25%；sum增长>20%且wall改善<15%。
slow正确结果不失败。current mandatory report畸形/缺失是report failure。输出HEALTHY/WATCH/
REVIEW_RECOMMENDED/INSUFFICIENT_EVIDENCE、reason codes和review actions，不产生可执行YAML。

最终aggregate以job级contents:read/actions:read读取最多30日内10候选run、最多3eligible同repo、push/main、
completed success、attempt1的health。PR不入trusted history；集成主机与其他runner产生的报告同样不入。
raw长度/digest/schema/context先验证；不执行、
不加载其配置；过期/失败则记录不足证据，不循环抓取。首轮无history正常；R1仅标记旧reference，不伪造v1health。
数值历史建议至少最近3个可比样本中2个；structural observation可立即建议review。policy/topology/runner/
patch/child-domain差异与test-set/group drift显式呈现，不能虚构按节点数归一化。group drift逐文件比较它在各分片的
成员digest集合：负载拉平后分片按轮次分发一个文件的节点，前面增删节点只让未变文件的部分换分片，不算drift；
拉平前分发的文件可能被重新切分，照实列为drift（只多报，不漏报）。

job elapsed、test elapsed、依赖关键路径、queue与job sum分开；当前run尚未结束或API不可用时cost为partial，
不能用已完成jobs之和假装完整成本。历史完整run可由只读API补足真实job成本。所有Markdown/labels escaped，
不输出credentials或任意environment values。维护只能通过普通reviewed commit，health不改U、不调worker、不retry。

新测试清单：ordinary或special；family/profile/group；估算成本/资源影响；扩展的既有assurance；可执行正反例。
依赖runner能力（如合格存储）的测试要声明该能力并让分支可观察；提前返回或skip不能充当正例见证。
应用存储类或SQLite类的测试文件都进入`Qualified 3.13`的清单：`tests/test_ci_workflow.py`从测试源推导这一集合
并要求job清单与之相等。该job在其runner上观察
[validation runner acceptance](../spec/validation-runner-acceptance-v1.md)第3、9行的前提，但不是该表的runner：
第0行不满足，托管CI不执行Gate 2的任何部分，其结果只是Gate 3证据。
不要求精确时间目标。phase start消费eligible health与适用lesson，midpoint/closeout评价alerts。
常规[phase-end acquisition整合](../development.md#phase-end-acquisition-consolidation)不要求health alert；
按实际Phase baseline分类new/changed acquisition与必要旧消费者，在audit-only closeout前安排实质工作。
保留独立断言、fresh identity/变异/进程隔离与source/wheel见证；共享说明不是collection allowlist。
复用当前timing/operation证据，只补必要的有界比较；handoff分别报告结构收益、wall-time与有据例外。
scheduler/topology/resource-policy的变动仍受本治理的证据要求和单独授权约束，不能从常规review推导授权。
