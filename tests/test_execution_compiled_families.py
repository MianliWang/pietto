"""Complete original named families are the source-side differential reference."""

import json

import pytest

import _pietto_sql_paired as paired_forms


def _kind(form):
    """The kind, query or table, of form ``form``'s selected definition."""
    return paired_forms.FORMS[form][1].split(" ", 1)[0]


def _paired_compile(directory, *, name="q16", policy="preserve", kind="query"):
    from pietto.compiler import compile_sql

    return compile_sql(
        str(directory),
        module="main.pietto",
        kind=kind,
        name=name,
        dialect="mysql",
        emission_contract="contract.json",
        literal_policy=policy,
    )


# S08's own keywords, which stay names in S16's and S10's forms.
_S08_WORDS = (
    "count min max partition preceding current row let group qualify inner join"
    " on Timestamp Date UUID"
).split()


@pytest.mark.parametrize(
    "form,key,word",
    (
        *((1, "previous", word) for word in ("sum", "all", "any", "unique")),
        *((1, key, word) for key in ("previous", "text") for word in _S08_WORDS),
        *((3, "n", word) for word in ("lag", "lead", "order", "count", "partition")),
        (3, "value", "lag"),
        *((6, "w", word) for word in ("sum", "all", "any", "count_distinct", "left")),
        *((17, "d", word) for word in ("sum", "any", "lag", "partition")),
        (17, "r", "order"),
        (25, "value", "lead"),
        *((1, "previous", word) for word in ("count_distinct", "join", "let")),
        *((3, "n", word) for word in ("left", "inner")),
        (3, "value", "on"),
        *((1, "previous", word) for word in ("count", "lower", "len", "where")),
        (17, "d", "trim"),
        *((28, "b", word) for word in ("lag", "any", "order", "partition")),
        (30, "n", "sum"),
        (30, "lhs", "lead"),
        (6, "w", "lower"),
        *((36, "added", word) for word in ("lag", "count_distinct", "where")),
        (32, "factor", "group"),
        (44, "ratio", "lower"),
    ),
)
def test_mysql_forms_take_another_slice_keywords_as_names(tmp_path, form, key, word):
    """One slice's keywords stay names in another's forms: a label or field so
    named still pairs."""
    names = dict(paired_forms.NAMES, **{key: word})
    directory = paired_forms.project(tmp_path / "p", form, names=names)
    result = _paired_compile(directory, kind=_kind(form))
    assert result.status == "VERIFIED", result.document


def _swap(text, old, new):
    assert text.count(old) >= 1
    return text.replace(old, new)


_S17_ITEMS = ("        plus = cash + k\n", "        minus = cash - k\n")


@pytest.mark.parametrize(
    "form,edit,other",
    (
        (17, lambda t: _swap(t, "left join", "inner join"), 19),
        (20, lambda t: _swap(t, "inner join", "left join"), 18),
        (24, lambda t: t[: t.index("        dist2 =")], 21),
        (42, lambda t: _swap(t, "= +cash", "= -cash"), 41),
        (38, lambda t: _swap(t, "cash * k", "k * cash"), 39),
        (36, lambda t: _swap(t, "".join(_S17_ITEMS), "        q16 = cash * k\n"), 38),
    ),
)
def test_mysql_variant_that_is_another_form_emits_it(tmp_path, form, edit, other):
    """A JOIN kind, a SELECT list, an operator or an operand order that makes
    one S11 or S17 form another emits as that form does."""
    directory = paired_forms.project(tmp_path / "p", form)
    main = directory / "main.pietto"
    main.write_text(
        edit(main.read_text(encoding="utf-8")), encoding="utf-8", newline="\n"
    )
    result = _paired_compile(directory, kind=_kind(form))
    assert result.status == "VERIFIED", result.document
    expected = _paired_compile(
        paired_forms.project(tmp_path / "other", other), kind=_kind(other)
    )
    assert json.loads(result.document)["sql"] == json.loads(expected.document)["sql"]
