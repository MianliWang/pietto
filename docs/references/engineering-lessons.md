# 工程教训：下一阶段可执行的输入

条目是已有审计与实际观察的行动摘要，不是新审批系统。phase start消费适用条目，midpoint/closeout更新限制与状态。

| 来源／根因 | 适用条件／行动 | 回归／限制／状态 |
| --- | --- | --- |
| Phase66 J01：共享声明曾抹掉use-local差异 | 共享模板仍按完整use specification核对两顺序、共享与隔离 | Q07及native named window witnesses；不禁止完整相同规格共享；有效 |
| J02：逻辑域、producer storage、结果表示混同 | Result binding先核对type/null/protocol/origin，再作显式lossless adaptation | width矩阵、R-A、V05；missing meaning不由Arrow补足；有效 |
| J03：构造与image共同犯错、丢尾 | 从retained authority独立重推完整集合；加coordinated mutation、多owner、missing-tail | R-B/R-C；bytes一致非runtime认证；有效 |
| J04：分别通过不代表串联消费者通过 | 每项required positive绑定完整同次consumer链及区分性negative | G8/F9与Slice01真实probe/CI链；不扩任意笛卡尔积；有效 |
| J05：receipt/时间/WSL成本逼近边界 | 预估真实分母与headroom；分CPU/等待/关键路径/sum；保留owned cleanup | 33MiB receipt、S1 guard；不删mandatory断言换快；有效 |
| J06：support缩减与计数漂移 | 精确owner与supersession，累计失败starts，不把unknown改PASS | B1及14/14 ledger；不重建无必要旧repro；有效 |
| Interlude V S1/S2：安全与加速、环境同步被混同 | guard不是优化；共享store仅run-local；所有工具固定已核验解释器 | 原环境/cache事件保留；--locked不禁止sync；有效 |
| S3：节点计数与artifact摘要不足 | 独立U、真实worker集合/终态、exact raw artifact identity；冻结前查全readers | script inventories与raw-transfer incident；历史v1不迁移成新证据；有效 |
| R1：文件依赖分组不等于耗时平衡 | 独立mode可native逐node安排；先审计fixture；依据实际reports观察 | 六mode完整保留；finish spread非最优性/idle CPU证明；有效 |
| Slice01：required observations与advisory建议分离 | collection/locality错误hard fail；不足历史明确INSUFFICIENT_EVIDENCE；配置只经reviewed commit变更 | 正负policy/health/probe tests；当前实际结果由Slice01 seal绑定；候选至完整验收 |

Slice02 消费 J02–J06：contract/producer/Arrow 三层分别保留权威；同根多 realization 与 foreign-root negative
分开；installed consumer 读取当前 wheel，独立报告验证实际 Int 值/类型/NULL 和全部负例。新模块即使不改 emitter，
也改变 native input closure，旧 receipt 不能证明当前候选。SDK readiness 与产品消费证据必须各自保留。

Slice03：freeze前必须按真实新增production/test文件逐项检查直接inventory readers；本次漏项触发有效HOLD，续行仅批准一个reader。中立description应保留provenance路径分组及ORDER引用，不能flatten后以共同遗漏的roundtrip自证。既有required product路径足够时不增加重复workflow下载。具体一个Enum程序的上游拒绝不能推广为全类型结论。

Slice04消费S03教训：freeze前逐项核对inventory/lifecycle/probe readers，使用既有required product链；Float signed-zero需要独立bits/value witness，schema/domain不能认证payload历史。native证据先准备普通独立文件及精确pair-only布局再计数运行strict checker。

Slice05：variable-width费用按实际UTF-8、offset与validity计算，供给slice必须先检查retained buffers再full validate；NULL槽任意payload不等于有效字符串。测试同时区分constructor拒绝、checker拒绝与独立value correspondence，不把domain PASS当原始行认证。

Slice06：下游representation的65位上限未证明上游能产生相应fact；共享semantic rule当时仍限38。先追踪fact生产规则并实测可达38/39边界；本次正确HOLD后由用户明确扩至65，旧合同不追认错误。语言scale≤p、producer scale≤min(p,30)和Arrow width是三个独立判断。

Slice07：先验证实际meaning producer与explicit consumption，再建立Arrow矩阵；补齐新runtime field对应的旧observation CUTOFF inventory，保持完整字段断言。处理新增optional authority时应同时测试字段删除的typed failure，并防止显式opt-in顺带开放本Slice未授权的旧lowering。SQL/数据结果观察、pure描述和source-value真实性仍是不同证据。

Slice08：完整schema与原始输入positional values是两种证据；同type同名column交换可能通过batch schema/domain，必须由独立原输入oracle拒绝。零行数组可合法没有data buffer，先遵守pinned SDK full validation再处理零长度，不能把owned constructor的分配细节当输入约束。S06/S07的先证可达域、字段删除typed failure、完整reader inventory及文档diagnostic scanner已纳入本Slice前置检查。

Slice09：声明extent先于候选消费，正常source EOF只在read操作边界解释；达到行数、empty批或cleanup成功单独都不够。累计处理费用使用每批max(logical,referenced)再求和，切片/重分批可改变成本；原值正确性仍由独立positional oracle验证。真实SDK无预读/weakref/close后返回值前提先测，罕见cleanup异常注明注入，不能把测试sentinel描述为自然SDK行为。

Slice10：先测真实capsule/close/owner保活；C handle release不代表独占buffer，也不保证关闭原checked source。协议消费后的SDK空metadata表示与跨C ABI异常表示应如实记录，保留原binding规则和原primary cause；不要将表示差异误判为值复制损坏或用归一化隐藏它。

### Phase67 Slice11：入口组合的验收责任

显式入口可直接别名已有owned builder/managed batch；raw reader应直接组合接受与delivery，不用C导出再导入绕行。source-specific lease在接受前capture，接受后claim失败由原session一次cleanup。logical Arrow与producer carriers分别建fixture；layout成本不强求相等，原值oracle与domain checker各司其职。细节与限制见[唯一S11合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-11.md)。

### Phase67 Slice12：transport与完成的责任

Arrow接受complete-message prefix不证明原有限结果完成。固定framing检测普通截断，caller extent仍交原session检查；源完成之后writer finalization仍可能失败。内部创建reader的接受前cleanup归transport，接受后的close归原reader owner，不能重复关闭或覆盖primary错误。

### Phase67 Slice13：依赖选择与安装证据

先测真实artifact metadata和local-wheel extra语法，再接CI。core/extra必须从两个干净prefix
安装同一个wheel；hash预置不能替代extra解析。metadata、wheel bytes和resolved origins共同
约束安装身份，SDK/version字符串本身不够；依赖公开可安装不等于private API已公开。

### Phase67 Slice14：真实观察与独立消费者

receipt replay的输入是原execution rows，预期答案只能用来核验；decoder与原值oracle不共用
同一个转换入口。先证明populated/empty可达，再扩固定corpus。原strict receipt证明与额外
consumer证明分开；frame/extent通过仍不能认证原值、重复行或DB未遗漏。解释器固定覆盖外层driver。

## Phase67 Slice15：whole-result law 约束

- 跨route只共享独立literal预期与positional观察格式；真实缺陷注入须改变实际消费者看到的值，不能仅损坏报告。
- 同值重分批可改变referenced-buffer与sum(max(A,R))成本；分别证明值关系和admission，不用RSS解释上限。
- handoff按fixture/native replay/descriptor/future execution分层；expected_rows与EOF不足以替Phase68提供执行authority。

## Phase67 完成审计的六条耐久教训

以下为Phase级行动入口；上方逐Slice记录保留其历史状态，不重写原授权或失败。S03 settled closure、
S06旧38合同与明确扩展、S12旧/当前格式、S14 timing addendum按[完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/completion-audit.md)
的准确supersession理解。条目有效；Phase67完成状态仍由S16唯一闭环规则决定。

| ID / origin-root cause | applicability trigger | required future action | witness / regression | limitation | evidence / next consumer | status |
| --- | --- | --- | --- | --- | --- | --- |
| P67-L01 / S06外层65不代表shared fact可达；S07必须先取得meaning | 新类型、driver事实、能力或representation桥接 | 从实际fact生产owner追到consumer，先证边界正/负；missing前提明确HOLD，仅经授权改上游；完整type/field/CUTOFF读者同时闭合 | S06真实38/39拒绝后批准1..65；S07meaning_premise/default missing及optional-slot删除 | 不以schema或SDK roundtrip赋予语义，不追认旧38规则为bug | [S06](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-06.md)、[S07](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-07.md)、`pietto-phase67-slice06-approval-refreeze.json`；Phase68 adapters/authority规划 | 有效；Phase68 FULL gate必需筛选 |
| P67-L02 / S14输入decoder若兼作expected会共同解释错误；S08/S15同type同名换值可过schema | 输入adapter、codec或多route差分 | 分开输入解码、实际观察与独立literal/original oracle；保ordinal、NULL、bits、coefficients及typed BAG重数；注入真实builder/bridge缺陷 | S14 test_original_value_oracle_does_not_reuse_the_input_decoder；S15 W10 copy注入、±0/换列/丢重反例 | data correspondence不等于来源认证或新的Pietto equality/collation | [S14](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-14.md)、[W10 helper](https://github.com/MianliWang/pietto/blob/177c2e18906f22c3d42a9b0c9d65944d9af5a21d/tests/_pietto_phase67_whole_result_probe.py)；Phase68 driver result integration | 有效 |
| P67-L03 / S01/S12完整message prefix可被SDK接受；S09 count相等不等于EOF | 有限结果、cursor终结、IPC或取消/cleanup设计 | 固定原extent/session，分别记录source、delivery、IPC、executor结论；每层有自己的normal/failed terminal；未知基数另行设计 | reader_terminal/identity、ipc_completion、integration_terminal_failures、W05/W07 | expected_rows不授权COUNT或可靠cursorrowcount假设；hash/EOF不认证DB完整性 | [D67.24–26](../decisions.md)、[S09](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-09.md)、[S12](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-12.md)；Phase68 extent/finalization与runtime errors | 有效 |
| P67-L04 / S08合法empty absent buffers、S10 foreign close不传播generator finally、S15 C-import empty offset损坏IPC | SDK/pin、ownership/protocol交界或异常路径变化 | 以小真实消费者验证零行/offset、copy/borrow/alias、close/控制异常；原carrier先validation/admission，再作必要已批准delivery处理 | SDK9、ownership_*、S15 W01实际失败及修复；W08 retained-before-copy | PyArrow-backed不等于独立C认证；owner retention不是nonmutation；wrapper close次数不是native callback计数 | [S08](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-08.md)、[S10](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-10.md)、[S15](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-15.md)及原失败；Phase68 lifecycle，Phase86/90后续桥接 | 有效 |
| P67-L05 / S03 receipt文件准备与S12 materially changed contract需要精确证据身份 | scope/format修订、HOLD/resume、CI/raw闭环 | 保留旧candidate/失败/累计计数，区分实际Git commit与计算tree；新合同重验受影响链，current receipts先普通独立副本/完整digest/argv预检再strict | S03明确7/7与4native终态；S12旧1066.976s/current1250.209s各归原合同；当前28raw规则 | 旧PASS不迁移；纯orchestration/docs续行仅在完整input footprint未变时复用；不把观察丢失改成PASS/FAIL | [历史对账](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/completion-audit.md)、`pietto-phase67-slice03-native-continuation-authority-v1.txt`、`pietto-phase67-slice12-continuation-authority.txt`；Phase68及后续publication | 有效；保留旧记录 |
| P67-L06 / S13外层解释器缺pytest；S14时间汇总需恢复；CI可比样本不足 | 长验证、installed/acquisition、成本或健康判断 | 同时固定outer/child解释器与安装来源；先小focused/reader检查，保留一次完整finding集；从结构记录生成费用并区分parent/stages、CIwall/runner sum/transfer overlap | S13仅补缺项恢复；S14 timing-recovery；S15 full1392.291s与CI699s分列 | 不把UNKNOWN填0，不将test-count增长当生产率，不由WATCH/INSUFFICIENT_EVIDENCE启动性能interlude | [package_smoke](../../scripts/package_smoke.py)、[S13](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-13.md)、`pietto-phase67-slice14-timing-recovery.json`；Phase68 FULL gate消费真实health与预算 | 有效 |

## Phase68 Slice01 consumption of P67 lessons

S01先测真实parameterized SELECT，不以ADBC文档或API名称判支持（L01/L04）；独立literal oracle保原值/位模式/重数，schema与value correspondence分开（L02）。
source/statement/transaction/delivery/cleanup分别记录，unknown cardinality不借COUNT或旧extent补证（L03）；本地实测与旧native replay保持不同证据层（L05）。
outer/child固定解释器，SQLite builtin module不能假定有独立__file__；原失败计入单一累计ledger，已完成case及时保存，时间未知不填0（L05/L06）。
当前S01仍candidate；准确支持/缺口只由最终绑定报告与唯一闭环规则确定，不因preliminary P02成功宣称三路线产品对等。

S01续行实测：selector只反映kernel readiness，buffered readline可能藏住已读控制帧；单owner raw framing和真实coalesced/fragmented/EOF/ACK反例关闭该缺陷。
MySQL helper调用不等于第二次native提交；prepared Execute、实际signal outcome与standalone SLEEP返回值须按真实接口分开记录。matrix6已重验完整57项；旧失败不抹去，不从局部成功推全域产品保证。

## Phase68 S02 bounded lessons

- 同版本标识需与源的实际不可变/保留契约相连；原提取者死亡后新session取得未捕获suffix才是R2，scan正例不迁移到全局算子。
- 文件namespace durability、metadata commit与job ACK分别观测；进程崩溃不是断电，WAL maintenance不是应用checkpoint。
- sink commit与本地ACK分离；稳定effect身份、payload/epoch/retention检查和可查询历史共同支持有限重试。

## Phase68 S03

- Provider definition evidence 必须与执行端使用同一 role/schema/deparse context；`pg_get_viewdef` 在不同 search_path 下文本不同。S03 在明确 pg_catalog context 捕获并验收，避免把表示差别误判成 domain 改变。
- 持锁事务观察 blocked query 时显式清除自己的统计 snapshot，再检查实际 session、SQL、active/Lock；缓存 activity 不能当成新控制观察。参见 [S03 合同](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-03.md)。
- Oracle 的物理宽度须从既有表示规则独立推导：MySQL UNION 常量 part 是 BIGINT，Arrow 有界 SMALLINT 是 int16。保留失败 raw，修正 checker 后只重读语义未变的记录。


## Phase68 S07

- 多跳准入修正限定在获准的 private route；同时保留 no-request 旧入口的精确拒绝控制，避免把新 consumer 权限扩散到原 emitter。见 [S07](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-07.md)。
- shared snapshot 不保证 tied intermediate choice 相同；guard/data 必须共享实际 producer evaluation，或使用明确且已验证的 refinement。runtime receipt 只属于原 live attempt。
- 预检覆盖所有新增协议和辅助 session；requested profile 与 native observed 字符串分开，真实 native fault 不伪装成注入，close 返回后核实实际 session 消失。完整 campaign 不承担这些诊断。


## Phase68 S08 source assurance boundary

- 完整 definition/dependency closure、definition lifetime 和 data snapshot 是三项独立责任。
  [S08 失败与 disposition](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-08.md#保留的失败及当前-disposition)
  保留两次 hidden-routine/MyISAM 1→2 反例与10-case metadata-lock失败；catalog可见性、
  transaction标签和声明不能互相替代。MySQL managed mode 的 lifetime 来自显式外部前提，
  compliance 未独立验证，native exclusion 未证明。
- [保留的独立审查反例](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-08.md#已保留的证据预算-hold-与续行)
  表明协调修改 context 副本仍可自洽；读者须核对实际 native 回复，不能只比对副本。
- PG/ADBC 的类似 source 风险仍未评估，当前 fixtures 未出现反例不证明一般安全。
  S09/S10 及后续 owners 应另行评估；本 Slice 不执行跨 dialect 审计。

## Phase68 S09 PostgreSQL source and driver boundary

- applicability：把原 test transport 提升为 private product owner 时，先区分 source dependency、
  definition/security lifetime、snapshot 和 provider retention。S09 的 PG18.6 原始 catalog 见证
  （外部 `phase68-slice09-20261001T220643Z`）只证明 hidden string-body dependency 与根 view
  definition 的盲区；没有执行可疑函数，没有 PG 1→2/MVCC 反例。回归 owner 是
  `tests/test_phase68_slice9_postgres_source_assurance.py`；新 disposition 见 [S09](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-09.md)。
- 实际 native reply 是 context/closure 检查的基准；修改所有派生副本仍不能改变实际 SQL 回复。
  raw Arrow carrier 与逻辑 scalar 分开，EOF/transaction/delivery/cleanup/cancel 分开。
  COPY 的 Arrow terminal 与 libpq ReadyForQuery 状态须按固定 driver 的实际协议核对，不能为
  通过检查而切换模式；当前实际见证及失败由 S09 probe/checker 保留。
- S10 重新取得每个 route 的明确前提与资格，不序列化 live receipt 或 compliance proof。
  新 PG ADBC 的闭合准入和 managed 条件不自动认证旧 PG rows，也不改写 MySQL 历史。
  S19 消费这些回归与 acquisition 成本后整合；S20 不再承担未完成的适配器实现。


## Phase68 S10

- Freeze the complete original rule-owner closure before native expansion: a
  compiled constructor must reuse admission, requirement and property laws,
  including retained unselected obligations and unused logical sources. Use the
  full original pure corpus plus correctly repinned deep corruption controls.
- Keep the original metadata/scalar/native/page readers as acquisition owners.
  Preserve full raw before checking, and repair/reconsume a checker defect
  without repeating an unchanged native history or accepting schema-only values.
- Measure the highest-cost composite under intended instrumentation. Restrict
  passive tracing to native boundaries, retain actual short-deadline/cancel
  controls, and separate a measured test deadline from product defaults and
  performance claims. See [S10](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-10.md).


## Phase68 S11

- Measure the storage runtime before trusting a mode name: a read-only WAL open
  created `-wal/-shm` here, so unknown formats are refused before any SQLite open,
  and connection settings are set and read back on every open.
- Derive lifecycle predicates from the actual owner state, not one route's
  vocabulary: PG rows close as `CLOSED`, ADBC/MySQL as
  `LOCAL_CLOSED_REMOTE_UNOBSERVED`. A three-route DB-less regression now precedes
  native pilots. See [S11](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-11.md).
- Process-history helpers must bound every pipe read; an orphaned forked
  descendant can hold inherited stdio and hang an unbounded reader.


## Phase68 S12

- An inode number identifies nothing across an unlink: ext4 reused it at once for a
  recreated file, so file object checks pair `(dev, ino)` with `st_ctime_ns`.
- Confirm an existing carrier accepts the actual root before building on it: the
  S10 IPC contract identity only exported source-language contracts, so compiled
  roots needed a narrow identity in the original IPC owner.
- When a core environment deliberately lacks an extra, split storage mechanics
  from the extra-dependent encoding instead of skipping; real extra-backed
  evidence then runs in the execution profile. See [S12](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-12.md).


## Phase68 S13

- Make contiguity structural where SQLite can hold it: a self-referencing foreign
  key from each acknowledgement's start to an earlier stop, plus unique starts and
  stops, keeps one gap-free chain without a cached cursor.
- Keep the fresh-trust half of an acceptance Arrow-free and build the Arrow binding
  only when data is read; core tests then exercise the whole protocol for real.
- A child that prints a payload line right before its barrier can strand the
  barrier in the parent's buffered reader; print the barrier alone. See
  [S13](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-13.md).


## Phase68 S14

- Recovery that re-enumerates from position 0 needs only exact per-position
  comparison plus a barrier: candidate files written before every saved island
  matched are not progress, so a late mismatch publishes nothing.
- Make a predecessor relation checkable in the write transaction (old members kept,
  new members produced by this attempt) instead of trusting a process flag.
- Never key test-side synthetic state by `id()` across tests; ids are reused. See
  [S14](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-14.md).


## Phase68 S15

- Put an effect and its deduplication decision in one row of the destination's own
  transaction: the primary key decides a concurrent duplicate, and an existing
  different row is an explicit conflict, never an overwrite or silent ignore.
- Derive delivered progress from per-occurrence observations, never from the last
  issued stop: a lost reply leaves a hole that only a later observation fills.
- A literal oracle may be a bag; judge position order against independently
  decoded saved bytes instead of assuming the oracle list order. See
  [S15](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-15.md).


## Phase68 S16

- Record the facts a later predicate needs in the same transaction as the terminal
  they describe; recompute eligibility from those raw rows at the visibility
  transaction instead of storing or inferring a success flag.
- Put every refusal check after a protection is taken inside the path that
  releases it; an early validity check outside that path leaks the protection.
- Compose two earlier probes' setups in one database by suppressing the shared
  statements, not by rerunning either whole: a rerun changes session state such
  as `search_path` for the next statement. See
  [S16](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-16.md).


## Phase68 S17

- Put the claim (the durable reservation of a future file) before the name can
  exist and check the global budget inside the same writer transaction; a fresh
  size sample before parallel writes is not admission.
- Treat a deletion as a durable decision taken under exclusion and observed only
  after directory synchronization; a later incarnation that finds the object
  already gone records `ABSENT`, never an unlink it did not perform.
- In process tests, read barrier lines before any buffered data line from the
  same pipe, and open a fresh workspace handle in every thread: SQLite
  connections are thread-bound. See [S17](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-17.md).


## Phase68 S18

- Witness each extra with one normal resolution into a fresh prefix from a
  verified wheelhouse; a preloaded environment plus a no-deps install cannot
  show that a selection is sufficient and non-polluting.
- Take artifact filenames from the lock instead of guessing platform tags, and
  transfer them in bounded chunks with recorded attempts.
- A driver can silently swap its native implementation (psycopg falls back to a
  system libpq on `PSYCOPG_IMPL` or a broken extension): check the selected
  implementation, and observe damaged installs with and without harness
  overrides. See [S18](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-18.md).


## Phase68 S19

- Package metadata and extras have CI-only installed readers: run the CI-shaped
  local consumer entry before a seal instead of discovering them on a failed
  main publication.
- A newer product boundary can invalidate an older harness's assumptions (S18's
  submit preflight refuses simulated runtime captures in an Arrow-only install):
  reread reused programs against the current owners before composing them.
- Persist parent-side observations (server-session ends, cut records) beside the
  child raw, never only in memory, so an independent consumer can rerun the
  original checker on the same bytes.
- Shape checker fixtures after a real pilot raw before trusting a law: fixtures
  generated beside the checker agreed with it while the producer recorded other
  fields (exclusion owners, killed-step facts, sink payload coordinates), and an
  independent verdict must re-run the original layer checkers over the raw
  rather than read the producer's own `checked` flag. See
  [S19](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-19.md).
- Run a reused control family inside its own original premise environment,
  workers included: moving only the family's parent process into the premise
  fixed a symptom, and the next campaign failed again at the worker.
- A damage proves a law only when that law is the one that rejects it: keep
  the damage coherent with every copy the original checkers re-decode
  (PostgreSQL fetches, MySQL binary row returns with their integer Bool
  carrier) and inside every declared column domain. Pilot raw need not reach
  these paths, so run the damage families over the whole campaign raw as a
  diagnostic before spending the authoritative check.


## Phase68 完成审计的耐久教训

下一个阶段或插段的 initiation 先筛选适用项，再说明消费方式与仍然存在的限制；不要求每个后续切片重跑全部消费者。

1. 包元数据与 extras 有只在 CI 运行的已安装读者（S18 C10）：发布前运行与 CI 同形的本地消费者入口，并把这些读者列为直接读者；
   输入不变的切片不必重跑。见 [S18](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-18.md) 与 [S19](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-19.md)。
2. 复用的控制族必须在它原本的前提环境中运行，连同 worker 子进程（S19 C24）：只移动父进程是治标，下一次 campaign 在 worker 处再次失败。
3. 损坏只有被它指定的定律拒绝时才证明该定律（S19 C25）：损坏须与原检查器重新解码的每个副本一致并留在声明域内；拒绝分支本身也应绑定
   指定的拒绝类别——S14 的无 basis 分支只要求失败非 abandon，S20 才用原始数据确认其为 `SINGLE_MATCH_VIOLATED`。
   见[全矩阵对账](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/completion-audit.md#全矩阵对账)。
4. 采纳依赖更新前查找每个字面 pin 读者：PR 自身的 CI 可以是绿的，而本地前提与配方消费者会拒绝运行（#82/#83）；更新后把原生合格
   profile 与当前锁定 profile 分开记录，未重跑的原生观察标为 NOT_OBSERVED，不因 wheel 相同而改称 REUSED_UNCHANGED。
   见[产品与依赖两个证据域](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/completion-audit.md#产品与依赖两个证据域)。
5. 单调时长、UTC 跨度、预留槽位与实测 CPU 是不同的量：S19 长命令的 UTC 跨度一致比单调时长多约 2.2–2.5%，wrapper 的
   `RUSAGE_CHILDREN` 不含容器内数据库，8 个预留槽下各组件实测约 1 核；新的并发上限须以实测内存与数据库容量为依据。
   见[成本复盘](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/completion-audit.md#成本复盘)。


## Post-Phase68 performance interlude

- Repetition multiplies through nesting: one plan built once was verified 522
  times and its root 526 times in one test parameter. Verify each exact object
  once per top-level call and let every new call verify again; see
  [call-scoped verification](../spec/post-phase68-performance-interlude-v1.md#call-scoped-verification).
- Count work, not time: guard repetition with counter laws (once per object per
  call, a loop-invariant vocabulary built once per check, an index check linear
  in its entries), never with stored totals or wall-time thresholds, and see each
  guard fail on the old code first.
- A call-scoped pass is keyed by every argument's identity, records success
  only, returns no stored result, and never spans caller code, another thread or
  an execution owner's attempt boundary.
- A bare `pytest.raises` cannot show a changed first-failure code; when changing
  how often verification runs, shadow-re-run every skipped check and pin the
  reachable codes.
- Size harness hang guards for a fully loaded campaign host, not the quiet one:
  the S14 history runner's 300 s guard already spent 248 s on a page-size-1
  recovery and failed a whole native attempt once six parts ran together; see the
  [native matrix claim queue](../spec/post-phase68-performance-interlude-v1.md#native-matrix-claim-queue).
- Throughput and latency are different limits: on the reference laptop eight
  native matrix parts completed about 11% more cells in the same time than six,
  but each statement took longer, and the product's fixed 10 s cap turned that
  latency into a failure.


## Phase69 与 Post-Phase69 插入期的耐久教训

Phase70 开局按下列条目调整（见 [Phase70 brief](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-70/brief.md)）；Phase69 [完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-69/completion-audit.md)与 Post-Phase69 插入期（下称插入期）保留的失败头不重写。

1. 只在 CI、hosted runner 或目标数据库上运行的消费者仍是失败头的主要来源：Phase69 的失败已发布头 `bf252faf` 与 `8d7877d8` 都只在 hosted 消费者上失败，由 `bf8c1344` 修复；
   插入期首个发布头 `8dcc610c` 一是 `.github/workflows/ci.yml` 中改名 helper 的字面入口未更新（重组的读者清单漏掉了 `.github/**`），二是目标 oracle 未随已批准的 INT fixture 更新，由子提交 `de887b62` 修复。
   改动共享模块的工作包列出它的直接语义消费者；新增或改名的入口在同一提交更新 `.github/workflows/ci.yml`；新增 SQL 发射变体的片在 Gate 2 封存前对候选树本机跑完整 PostgreSQL/MySQL 目标清单。
   这扩展 Phase68 完成审计教训的第 1 条，不取代它。
2. 字面 pin 读者再次漏同步（Phase68 完成审计教训第 4 条复发）：Dependabot #84/#85/#87 的 PR CI 因未同步的字面读者失败（安装选择测试中的 Ruff pin、Arrow 身份读者、两处 Action SHA 的 workflow 读者），
   同步后合批合入。合入依赖更新前搜索全部字面 pin 读者，把同一 pin 的全部读者放进同一提交，并在封存前跑与 CI 同形的本地消费者入口。
3. 全部通过不等于全部收集：插入期的一次权威验证中，`tests/test_ci_results_governance.py` 导入 `scripts` 时依赖当前工作目录，46 个节点因此静默缺席，由独立收集计数发现；
   `pytest.ini` 随后设置 `pythonpath = .`，并经所有者批准重跑。每个 Gate 2 记录带独立收集计数与预期节点增量，二者不符即停。
4. 聚焦集合必须包含被改共享 owner 的直接消费者：Phase69 S02 候选的聚焦检查漏掉了既有执行 owner，非权威全量预检发现 9 个回归；插入期用了 5 次非权威全量预检才收敛。
   多 worker 合入的批次在权威运行前先做一次非权威全量预检；新增节点种类时，先让按类分派的遍历器对未知节点失败关闭，再让新节点越过准入，见 [Phase70 路线](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-70/slices.md)的 S01 与 S02。
5. 版本字样不是构建身份，文档也会滞后：`8cc6d5cb` 的包版本仍是 `0.1.2`，但 extras 已选 `pyarrow==26.0.0`，与已发行 `0.1.2` 的依赖闭包不同；原生或安装证据绑定实际构建输入，
   不因版本字样相同而混用发行字节或旧驱动证据。提交时写下的 pending 或 candidate 措辞在 CI 之后没有专门提交更新，由下一个生命周期提交同步；删除或改名测试、升级 pin 时，
   同时搜索文档中的旧路径与旧版本（Phase70 路线发布更正了 `docs/execution.md`、`docs/project-package.md` 与 `docs/development.md` 中这样的滞后文字）。

## Phase72

These apply from the Phase73 lanes on; the [Phase72 completion audit](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-72/completion-audit.md) keeps the failed histories.

1. Lanes must type-check the tests they touch. The first batch-1 Gate 2 failed on 14 errors in four lane tests: the lanes had run `pyright` on `src/` only. Every lane brief requires `pyright --project pyrightconfig.tests.json` on the changed tests before the diff is handed over.
2. Repository-wide locks fail only on the integrated tree: the layering policy of the project model, a source-substring guard and the canonical `PIE-` code form each failed after lanes that passed alone were merged. Before Gate 2 the integration runs the repository-wide owners (the `test_repo_*` files, the layering and code-form tests) on the merged tree, and a lane runs them on its own tree.
3. A relayed owner message is for the lead. Messages relayed into running subagents were answered instead of the task, a verifier then checked an empty diff, and one subagent wrote an owner-answer file. Each brief says so; only the lead records owner answers; a verifier first checks that the diff it reviews is not empty.
4. A verdict comes only from real outputs. One lane left a comparison verdict built from fabricated outputs. A comparer writes its verdict only from the outputs of the run it judges, and its self-test feeds fabricated outputs that must fail every fail-open shape.
5. A real-database result binds the SQL bytes it ran. After a lane repair, re-emit every statement of the earlier runs from the new tree and compare the bytes; only changed statements need a new run. The total campaign is this replay plus the forms no run has covered.
6. Check a reader's real tolerance before refusing for it. The batch-1 MySQL refusal of a project `same_value` GROUP BY key rested on a wrong premise about the result reader; one probe of the shipped `==` form disproved it.

## Phase73

These apply from the Phase74 lanes on; the [Phase73 completion audit](../phases/phase-73/completion-audit.md) keeps the failed histories.

1. A reviewed observation digest moves with every AST or IR field. The Phase72 batch-2 Gate 2 failed on a pinned canonical observation after one new `JoinClause` field with a default value added 15 bytes to each of 21 records. A lane that adds a dataclass field runs the harness differential owners before it hands over its diff and reports each pin that must move, with its cause; the integration runs them again before Gate 2.
2. Refresh the environment after a version change. The same Gate 2 first failed on 16 harness tests because the integration environment still carried the previous package version's metadata. After any version change, `uv sync --locked` runs in the integration worktree before Gate 2.
3. A database package runs one container per lock hold. Five Phase73 packages started PostgreSQL and MySQL together and could not run until they were rebuilt to start, use, save and remove one container at a time, with the oracle unchanged. The lane rules and every new package follow that shape.
4. Integrate from the lane worktree, not from its candidate file. Lane runs stopped by pauses and a network outage left newer edits in the worktree than in the recorded diff. The integration takes each worktree's unstaged diff and its untracked files, compares them with the recorded hash and uses the worktree when they differ; a resumed lane first reads that difference and continues from it.
5. Record state as the work goes. A host restart ended the batch-2 workflow on every agent after its integration had finished; the resumed run skipped that step because its result was on disk, but the interrupted lane runs lost their command counts. Lanes write their results and budget as they go, and a resume starts from what is recorded.
6. A form that waits for its database run ships refused. The batch-1 integration first carried the MySQL conditional count before its run; the review caught it, and the lane's prepared refusal went in instead, with the opening kept as a reversible change for when the run passes.
7. Two lanes that extend the same node can collide in meaning when their text merges cleanly. S06 and S02P both taught the project walkers `GeneratorExpr`; the merge kept both branches, the earlier one hiding S06's list-aware branch, and S02P's project normalizer rewrote S06's list generators. The integration reads every walker that both diffs touch and runs both lanes' owners before it records the step.

## Phase74

These apply from the Phase75 lanes on; the [Phase74 completion audit](../phases/phase-74/completion-audit.md) keeps the failed histories.

1. A failed database cell is first a question about its judge. Two Phase74 runs failed cells whose outputs were right: one judge kept only one-column rows, another expected rows without their group column. An independent integrity audit reads the saved outputs before a failure keeps a form refused; a judge defect is fixed by an erratum file and a fresh run, the failed run is kept, and the old outputs are never judged again.
2. When the base moves under a built series, carry the base change, not the resolutions. The batch-1 series was built on a head whose CI then failed; the repair child became the Gate 0. The integration applied the base delta to each step tree with plumbing and compared each step's changed lines before and after, so no conflict was resolved twice and every step kept its meaning.
3. A witness named live must build a live template. Phase73 found compiled-bundle tests that called themselves live-template witnesses; three of the four Phase74 aggregate lanes wrote the same shape again (a docstring that says live, a test that only loads a compiled bundle). A review reads which templates a witness prepares, not its docstring, and the acceptance table cites only tests that call `prepare_live_template` or `compile_query`.
4. Open a refused form where it was refused. When a slice opens a form that a parametrized test refused, it extends that case's branch instead of adding a second test; one Phase74 test rebuilt a project that another case of the same file built only to assert that it was VERIFIED, and the acquisition review folded it back.
5. Write the closing example early. The two-module example of the worked example found a limit no slice witness had met: a def that inlines to a conditional in a query that another query joins blocks that JOIN. A slice that adds a reusable form writes one example that combines it with the forms users write beside it.

## Phase75

These apply from the Phase76 lanes on; the [Phase75 completion audit](../phases/phase-75/completion-audit.md) keeps the failed histories.

1. A line starts from the head it will publish on, or names the base its replay carries. Phase75's lines started beside Phase73 and Phase74 on earlier trees and were replayed onto `main` three times; one replay sat on a Phase74 tree that its own batch audit then repaired, and its verifier's blocking finding was that stale base. A replay carries the base delta with plumbing and compares each step's changed lines before and after; a brief names the base tree, and a verifier checks that tree before it reads the change.
2. One file has more than one URI. VS Code sends a Windows file as `file:///C:/...` and as `file:///c%3A/...`, and a WSL file under the percent-encoded host `wsl%24`; `pietto lsp` published a module under one spelling and then cleared the other, which VS Code takes as the same resource, so the diagnostics vanished (the high finding of the batch-1 audit). An editor surface keys files by their resolved path, clears every other spelling of a path before it publishes that path, and tests each spelling a client sends, with a case-folding path type too.
3. A test that can skip can pass without running. The extension's snippet check passed by skipping when its interpreter was not set, its process checks did nothing off Linux, and Pietto's test of two names that differ only in letter case skips on the Windows jobs. A test that needs an environment fails in the run that is meant to provide it and prints a skip line anywhere else, and an acceptance record counts skips beside passes.
4. A lane writes only under its own name. A Phase75 lane wrote a source export, a temporary index and a diff in the shared scratch root, inside a folder another lane had made; the extension lane and the batch-2 assembly lane each ran `git write-tree` in a checkout that was not theirs, the second through a `cd` lost to a background job. A lane keeps its scratch, temporary indexes (`GIT_INDEX_FILE`) and logs in its own folder and gives every repository command an absolute path.

## Phase76

The [completion audit](../phases/phase-76/completion-audit.md) preserves the
source, runtime and publication boundaries behind these lessons.

- **76-1 — Bind the executed input, not a nearby inventory.** A copied DB
  package must rebuild and verify the actual project/file argv against its
  registered bytes. Retain the execution root when later validating the
  immutable snapshot; SQL equality does not prove a different input was read.
- **76-2 — Preserve occurrences across every reader.** A real aggregate leaf,
  outer result, alias use and native parameter occurrence are different
  identities. A single-value dictionary cannot represent repeated reads.
  Change all callers when an occurrence protocol changes, including the
  independent window verifier, and retain its forgery checks.
- **76-3 — Carry authored literal identity through active uses.** A specialized
  use can require preservation of all active reads of the same authored
  literal. Equal values, unrelated literals and retained inactive contexts do
  not share that authority. SQL lowering may repeat a child expression, so
  source-alias correspondence follows the actual parent operand rather than
  an assumed one-to-one count of every child range.
- **76-4 — Keep numeric and evidence claims bounded.** SUM's checked cast is
  not a cardinality or multiplication proof. Primitive probes, emitted SQL,
  actual DB rows, source-free readers and package/release acceptance each need
  their own evidence. Correct a judge with an erratum and a new run; preserve
  its old failure.
- **76-5 — Move complete behavior checks to their product owner.** Shared
  acquisition must keep strict parse/semantic checks and all fresh witnesses.
  Verify actual global bindings when transplanting tests; identical names can
  refer to different helpers. Preserve whole assertions and parameter cases.
- **76-6 — Reuse by input closure and report unknowns.** Source equality can
  preserve a corpus result through audit-only changes; a matching wheel name
  cannot establish matching package bytes. A collector that saves only at the
  end has no adoptable partial result after timeout. Final CI health selects
  the required quiet-host profile; earlier timing preparation is not a result.

## Phase77

These apply from the Phase78 lanes on; the
[Phase77 completion audit](../phases/phase-77/completion-audit.md) keeps the
failed histories.

1. An opening reaches every route of its form. Phase77 opened MySQL forms
   for `emit-sql` and `execute()`, and a later survey found R2 running 68 of
   them through refined statements that no native run had covered and
   failing 169 at their first page with no public reason. A slice that opens
   a form states what each route that can reach it does (emission, compiled
   replay, execution, `save`, R2) and tests that statement.
2. Test rule two with statements refused for another reason. S05 and S06
   reported `main`'s blockers for their own refusals but not for a
   257-character label beside them, which only the stacked batch's
   comparison found. Each opening's refusal tests include a statement that
   `main` refuses for an unrelated reason, on both targets.
3. A Linux Gate 2 does not see Windows test failures. The first `0.1.12`
   batch passed 28,107 tests on Linux and failed 26 on each Windows job: a
   helper wrote files with `Path.write_text`, which adds carriage returns on
   Windows, and a test reached a Linux-only `fcntl`. A test that compares
   bytes writes bytes, and one that needs a platform module skips where it
   is missing, as its neighbours do.
4. Run the launch path before a freeze. Native runs that the audit lists
   were void or unqualified through their own experiment: a TLS fact turned
   into a string, a seed table that warned, a wrong preregistered cleanup
   terminal or native length, sorted record keys, a judge that read another
   record shape than its client wrote, `Text` bytes compared undecoded, and
   a slot suffix starting with `-` that `argparse` read as an option. A
   freeze's self-check runs the real launch command with its real arguments
   and judges records that the real client wrote; a void run is kept and a
   new freeze fixes the harness.
5. Check the engine before dispatching. After a host restart the Docker
   Engine stayed down for about six hours, and every lane that needed it
   stopped at its precheck, one by one. The integrator checks each engine
   endpoint before it dispatches database work.
6. Continue an edited workflow fresh. A multi-lane workflow resumed after
   its script was edited restarted finished agents instead of replaying
   them. A changed workflow starts as a new continuation that names the
   completed results it reads.

## Phase78

The [completion audit](../phases/phase-78/completion-audit.md) keeps the
evidence behind these lessons.

- **78-1 — A midpoint is a stop the dispatch encodes.** B1's S03 opened
  before its midpoint, DuckDB B2 ran T06–T08 before the owner answered its
  midpoint (PL.54), and SQLite B2's lane ended after S10 with no midpoint
  record until its closeout. A route's midpoint ends one dispatch; the next
  starts only after the record and the owner's answer. 80-5 says where the
  record lives; this is the stop that produces it.
- **78-2 — Know what a library's check runs on untrusted input.** SQLite's
  `integrity_check` computes a file's index expressions, partial-index
  `WHERE` clauses and virtual generated columns, outside the authorizer and
  in steps the progress handler cannot split: a 12 KiB file ran 94.5 s
  under a 20 s deadline. Before a defence relies on a library routine, list
  what the routine evaluates and which controls reach it, and refuse input
  that carries code of its own.
- **78-3 — A size cap bounds the measured shape; the deadline bounds
  time.** Files of 239 to 255 MiB were checked and read in 8.4 to 17.4 s,
  while one with 13 randomly keyed indexes at 253 MiB ran past the 20 s
  deadline, so the cap went from 256 to 128 MiB; that shape took 10.9 s at
  117 MiB, about half the deadline, so a file with more indexes can reach
  the deadline under the cap (*inferred*). Set a cap from the slowest
  adversarial shape measured cold on each interpreter, not a typical one,
  and keep the deadline as the real bound on time: no size cap holds every
  shape the format admits.
- **78-4 — A keyword the target can read as a name needs a cell beside that
  name.** SQLite reads `TRUE` and `FALSE` as a column or output of that
  name, so published single-file SQL could return wrong rows, and only a
  later review found it (PL.54). Emit a spelling no name can shadow, and
  keep a native cell that puts each emitted keyword beside a column and an
  output of the same name.
- **78-5 — A read-only claim names the files it touches.** A `mode=ro` read
  of a WAL database creates missing `-wal` and `-shm` files and rewrites the
  `-shm` file, which the Gate 1's "no writes" had not foreseen (PL.59).
  List the directory around the input before and after a read, and state
  each file the read touches.
- **78-6 — Decide where a class that needs an extra runs without skips.**
  The route's native cells need PyArrow while the authoritative core
  environment has none, so the qualified class first made Gate 2
  unsatisfiable; the core now counts the skip and a second run with the
  extra admits none, and VR2's acceptance would have refused the counted
  line, as a reading of its receiver found before any split ran, until the
  VR2 fix that publishes with S16 let a split Gate 2's local receipt accept
  it from the route's file only. A route that adds such a class names,
  before the first run, the environment that runs it without skips and
  checks every consumer of its skip lines.
- **78-7 — A module memo does not cross CI shards.** CI spreads
  `tests/test_sql_sqlite_native.py` over three shards, so the coverage law,
  which reads every project cell's emission from a module-scoped memo,
  emits two thirds of them again: 9.5 s on Python 3.13 in CI, 0.32 s with
  the file on one worker. A test that reads a whole module memo has its file
  placed whole or acquires only what it checks.
- **78-8 — The engine path is a fact of each boot.** B1 reached Docker
  Desktop's Engine through a real socket. Before R1's first lane, a
  boot-time rule of another engine's package had linked the Docker socket
  paths to that engine, and the lane's client failed with an input/output
  error from Docker Desktop's CLI mount, while the Engine itself was
  running; the lane's own check stopped it before any freeze (PL.56).
  Before each campaign, check from the lane's environment, after the last
  boot, where the socket really leads and that the client runs (77-5); the
  driver sets the client and `DOCKER_HOST` itself rather than trusting a
  shell environment that may point them at another engine.

Lessons 78-9 to 78-12 come from B2's second tier, whose
[record](../phases/phase-78/route.md#b2-second-tier-record) keeps their
evidence.

- **78-9 — Census the reference before a replay's Gate 1.** PostgreSQL
  project mode writes no statement for three forms that S14 and S15 open
  and for any `Bool` comparison, so R2 and R3 could not reach five forms,
  and each batch needed its own owner dialog to open them on native cells
  alone (D78.16, D78.17). Before a replay's Gate 1 asks what it covers,
  emit each planned form through the reference pipeline, list what it
  refuses and put the native-only question to the owner once.
- **78-10 — A cell must tell its form from the nearest wrong one.** R3's
  package review found no entry for an `on` of two equalities joined with
  `and`, and its second review found that the chain of three inputs on
  `Text` keys gives the same rows read as a LEFT or an INNER JOIN, since
  every key it reads has a match. Give each cell's data a row that the
  nearest wrong reading changes: a LEFT JOIN a row with no match, a
  conjunction a row that meets one equality only.
- **78-11 — Merging parallel slices writes rules none of them owned.** S13a,
  S14 and S15 were written in parallel; at integration a window over a JOIN
  needed a refusal and S14's proof needed each input's `int_range`, rules
  no slice had written, and both shaped R3's bytes. At integration list
  the combinations of the parallel slices and give each a refusal or a
  cell, with a test, before the replay freezes.
- **78-12 — Bind a campaign to its inputs, not to `main`.** R2's dispatch
  pinned `main`, a rule copied from its template, so a push 13 s before the
  attempt counted as a breach and stopped the lane, although none of R2's
  inputs moved and the lead ruled that the attempt stands; R3's dispatch
  recorded such a move instead. A campaign's stop rules name what it reads
  (the bound head, the frozen package and the Engine) and record a move of
  anything else.

## Phase79

The [completion audit](../phases/phase-79/t2-completion-audit.md) keeps the
evidence behind these lessons, with the [B1](../phases/phase-79/completion-audit.md)
and [B2](../phases/phase-79/b2-completion-audit.md) audits.

- **79-1 — State an engine's batch boundary as a bound.** D79.27, and a draft
  of the specification before the batch reading's commit, said that each batch
  holds `batch_rows` rows, the last the rest; a dry run of the native matrix
  on a draft freeze then saw a left JOIN's six rows in batches of 4 and 2,
  since DuckDB's reader ends a batch where its result chunk ends. The
  published specification has always said "at most `batch_rows` rows", and
  D79.30 corrects D79.27's words. Write a library's chunking as "at most",
  with an empty chunk skipped, until every shape that the route admits has
  been measured, and let the checker judge sizes by those bounds.
- **79-2 — Streaming moves errors into the reads and can strip their
  class.** DuckDB raises an error that occurs while a batch is read as
  `OSError`, while the same error at the reader's creation keeps its class,
  and which of the two a statement meets depends on its plan. A route that
  reads in batches classifies its failures by its own flags and by fixed
  words that its SQL writes, never by the class name it receives.
- **79-3 — Rehearse the real launch on draft freezes.** Four dry runs of
  U0 and U1 with the real launch command on draft freezes found two producer
  defects, one of them a sub-case chosen by the end of its name, two oracle
  defects and a wrong sentence of the specification, all before the freeze;
  the frozen run then accepted every unit on its first attempt. Rehearse
  with the launch command itself, and choose a fixture by an explicit field,
  never by a pattern of its name.
- **79-4 — Key an adapter's state by the read the plan gives, not by the
  source.** The first JOIN landing numbered fields and registered names by
  source, so one source read twice could not be told apart and was refused
  as *derived*; the verified plan already gave each JOIN input its own
  ports, and numbering by read admitted the self-join with no plan change
  (D79.29). Before an adapter refuses a form as indistinguishable, check
  whether the plan already distinguishes it.

## Phase80

The [completion audit](../phases/phase-80/completion-audit.md) keeps the
evidence behind these lessons.

- **80-1 — Check what a `-I` child imports.** `-I` ignores `PYTHONPATH` and
  `PYTHONDONTWRITEBYTECODE`, so a child of a venv whose `.pth` names another
  checkout tests and writes into that checkout. Run such children from an
  environment installed from the tree under test.
- **80-2 — Gate a test by its entry point's platform.** A collected test that
  calls a platform-gated entry point carries the same predicate; otherwise
  the other platforms' CI jobs fail on it.
- **80-3 — Admit before the target sees the value.** A target library may
  panic instead of raising a Python error, as Polars 2.1.0 does on
  decimal256. Admission runs first; a target's failure is not a refusal.
- **80-4 — Plan shared resolutions as one commit.** One lock that resolves
  several packages' extras, or one seam that holds several slices' cases,
  cannot be split per slice at integration. The route names such commits,
  or gives each slice its own files, before the lanes start.
- **80-5 — Record the midpoint where the closure can read it.** Parallel
  lanes can meet the midpoint inputs without any record holding them, and
  the closing audit then reconstructs them.

## Phase81

The [completion audit](../phases/phase-81/completion-audit.md) keeps the
evidence behind these lessons.

- **81-1 — Time a cross-process hand-off by its own timeline.** A test of
  two writers slept 0.5 s after the second printed that it was submitting,
  taking it to be waiting on the write lock, and then released the first;
  the second writer still spent about 0.5 s importing the compiler before
  it asked for the lock (about 1.3 s with no bytecode written), and its
  five-second busy wait ran out once, in a loaded run, when the hand-off
  took longer. Before a test races a product timeout across processes,
  record each process's monotonic marks once, put the barrier after the
  slow work, and give the wait a margin that no host stall reaches.
- **81-2 — Write a record's sentence from the public output it states.**
  81-A's review rounds kept finding new text that the CLI did not bear
  out, such as a stage and code that a JOIN ORDER BY sentence named and a
  count cell's field written as a plain `Float`; every repair began by
  probing the CLI. Run the public entry first and write each new claim
  from its output, with the probe kept beside the record.
- **81-3 — Say which release carries a new claim.** Phase81's platform
  claims were first written into pages that describe `0.2.2`, which
  carries none of them, and a review found them; the capability page now
  marks such cells "not in `0.2.2`". A claim that lands between releases
  names the release that carries it, or says that none does yet.
- **81-4 — Document a refusal where the form is documented.** Project
  PostgreSQL has refused a keyless `count()` window since `0.1.10`, and a
  decision row named it, but the window paragraph and the capability cell
  that describe `count()` over a window did not, so an external audit read
  the single-file SQL as a project promise. A refusal of a form that the
  pages describe goes into those pages, with a test that names its detail,
  in the commit that decides it.

## Phase82

The [completion audit](../phases/phase-82/completion-audit.md) and the
route's [P09 record](../phases/phase-82/route.md#p09-record) keep the
evidence behind these lessons.

- **82-1 — Bound each universal sentence of a contract by the code.** The
  external review of the freeze's contract pages returned 37 findings, all
  real, though each page had passed its own review rounds; most were
  sentences that said "only", "every" or "never" about a surface whose code
  had exceptions, such as a JSON freedom that a promised encoding
  overrode, a restart that the code identity needs and refusals that the
  matrix gave one detail where the route gives several. Before a page
  freezes, check each universal sentence against the code that would break
  it, and narrow the sentence to what the code does.
- **82-2 — Keep a parallel lane's anchors.** γ's first build renamed the
  policy's heading on correctness and fail-open repairs to name security
  repairs too, while a parallel lane's fragment linked the old anchor; the
  rebase would have broken that link. A lane that edits a page that other
  lanes write keeps its headings, and adds text under them.
- **82-3 — Script an edit that a rebase must repeat.** Archiving the
  release notes moved 15 sections and retargeted 150 links in 11 files,
  which any rebase onto new documentation must redo. Such an edit is a
  script, kept beside the record, that is idempotent and runs again after
  the rebase, not a hand-made diff to resolve.

## Phase83

The [completion audit](../phases/phase-83/completion-audit.md) and
[PL.137](../decisions.md) keep the evidence behind these lessons.

- **83-1 — Place each disposition at its line before the release.**
  Phase82's record of the external review listed CX-01 as repaired in the
  batch's commits, and it passed the freeze's reviews; only the release
  audit's check, which placed each of the 37 dispositions at a path and
  line in the release commit, found that no commit had repaired it, and
  the erratum then went to the owner at a stop point. A record that a
  finding is repaired names the commit and the line, and a release checks
  each one there, not in the record's own words.
- **83-2 — Settle a release's trust questions at its Gate 1.** `0.2.2`
  waited about four hours at its publication for the owner's word on idle
  editor processes. Phase83 asked the credentials and the quiet host at
  its Gate 1 (PL.135 (4)), so the publication ended within about two
  minutes of its natural CI turning green, with the process list recorded.
- **83-3 — Finish the audit and its repairs before the one Gate 2.**
  `0.2.2`'s release trees took four Gate 2 runs around a typing failure
  and the batch audit's repairs. Phase83 ran its audit, its fix round and
  CX-01's erratum on focused checks first, so its one Gate 2 sealed the
  final tree and built the files that were published.

## Phase90

The [completion audit](../phases/phase-90/completion-audit.md) and the
route's [midpoint report](../phases/phase-90/route.md#report-lead-with-l4s-records-2026-12-08)
keep the evidence behind these lessons.

- **90-1 — A corpus cell and its fix enter a landing together.** L3's
  first Gate 2 failed on an execution cell that the sandbox's baseline had
  gained after L3 was cut, with a fix that L3's Rust branch did not hold;
  it cost a re-cut, a rehearsal and a second Gate 2 of 107 minutes. A
  landing's comparison takes its baseline from the snapshot that its code
  comes from, and a cell added later waits for the landing that carries
  its fix.
- **90-2 — Freeze a Gate 2's inputs for the whole run.** L4's Gate 2
  passed on its fourth launch: one launch stopped at its preflight while
  the sandbox's pools still worked, and one failed 31 minutes in when a
  record commit moved the sandbox's head under the corpus step. A Gate 2
  that reads another tree requires that tree unchanged from its start to
  its end, so the pools and every workflow that may commit there stop for
  the whole run, not only for its preflight.
- **90-3 — Size a native job's limit by its cold build.** L4's natural CI
  found no cache entry and cancelled `Native / Rust checks` at its
  60-minute limit, so its head stayed red and a child gave the job 90
  minutes; the cancelled run had saved no cache, so the child's run built
  that job cold too, in 46.93 minutes. The first push of a landing that
  changes `Cargo.lock` builds cold, and a job's limit comes from its
  measured cold build.

## Package compilation (PC and PC2)

The [completion audit](../package-compilation/completion-audit.md) keeps
the evidence behind these lessons.

- **PC-1 — Write a byte-compared test's inputs as bytes.** PC's test
  `test_fmt_keeps_a_package_target_as_written` wrote its sources with
  `write_text`, which writes Windows line endings on Windows, and `fmt`
  keeps a source's line endings, so the test failed only there. No
  Windows run came between PC's landing and the `0.2.5` release commit,
  so the `windows.yml` run dispatched on the release commit found it, and
  the tag went to a repair child. A test that compares bytes writes its
  inputs as bytes, as the other `fmt` tests do.
- **PC-2 — Check a test's storage class before it opens a workspace.**
  PC2.02's test of the direct routes opened a job workspace on any
  storage. Development runs on unqualified storage had failed it the
  same way since 2026-12-10, and the failure was filed as environmental;
  the host's Gate 2 passed it, but `main`'s runtime partitions on hosted
  storage refuse such a workspace, so PC2's natural CI failed it in the
  partition that ran it on each runtime and in three aggregate jobs. A
  failure that appears only off qualified storage is a missing
  storage-class gate when CI runs the test there: a test that needs a
  storage class checks it after the checks that need no workspace and
  before it opens one.
- **PC-3 — A file that applies a class joins its qualified list in the
  same commit.** The repair child's first draft applied the storage class
  in a file that `ci.yml`'s `Qualified 3.13` job did not list, as
  `tests/test_ci_workflow.py` requires every such file to be; the release
  batch's audit rated it high. Running that test beside any test that
  gains a class finds it before an audit.
- **PC-4 — A readiness wait ends in a stated failure, never a
  fall-through.** In PC2's first Gate 2 a server's container passed its
  readiness check inside the container while the port that Docker
  published for it on the host refused every connection for the whole
  wait, as another slot's containers were created and removed; the wait
  fell through silently, and the test failed on the refused connection.
  The sandbox's server scripts now replace a container whose port never
  accepts a connection and fail with that reason after three.
- **PC-5 — Keep the lead's worktrees and agents out of the sandbox while
  a Gate 2 runs.** During PC2's first Gate 2 the lead started the release
  commit's preparation in a worktree under the Stage 2 sandbox, whose
  launcher fails a run when a process other than a Teach client works
  there during its quiet checks: the check reads each process's working
  directory. The lead stopped the work within a minute, removed the
  worktree and started again outside the sandbox; the run's preflight
  record was empty. When stopping a run's processes, name them by id: a
  pattern on the command line matched the lead's own shell once.
- **PC-6 — Check every release condition by script, not by memory.**
  PL.153 (3) and `AGENTS.md` require the lead's two local rebuilds of
  the Linux x86-64 wheel by `scripts/rebuild_release_wheel.py`, each
  byte-equal to CI's wheel. No script checks that they ran: the release
  script's preflight does not ask for them, and the lead's steps for
  `0.2.5` replayed those of `0.2.4`, so both publications went out
  without them, and only the review of `0.2.5`'s records found the gap.
  A condition that only a person remembers gets skipped; each release
  condition gets a check that the release script runs.

## Build time

- **BT-1 — A trait used as `dyn` keeps its methods apart from
  `Send + Sync`.** For a vtable rustc (1.100.0) checks the trait's own
  supertraits through its methods, with its new trait solver. Over the
  plan's recursive records, in a crate with `recursion_limit = "1024"`, the
  first method's check takes about four minutes, however few methods there
  are. Nine crates and test binaries spent them, and `-Ztime-passes` shows
  them in `monomorphization_collector_graph_walk`: 261 s of the 302 s of
  `pietto-emit`. With the methods in `EmissionArtifactMethods` and
  `EmissionArtifact: EmissionArtifactMethods + Send + Sync` empty, that
  crate takes 38 s. The type checker proves the same bounds in one to three
  seconds, so the impls, a generic function, a spawned closure and
  `Arc<dyn Any + Send + Sync>` need nothing. Five older traits still hold
  methods beside these supertraits: `CallerTable`, `CompiledEmissionCheck`,
  `CompletionPort`, `DescriptionCheck` and `ExecutionChecks`. A profiled dev
  build of `pietto-emit` on 2026-12-22 showed no vtable proof of 0.02 s or
  more; split one when it is next changed or a build shows its cost.
