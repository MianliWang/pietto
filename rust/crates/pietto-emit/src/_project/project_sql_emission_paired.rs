//! Mirror of `pietto._project.project_sql_emission_paired` (`src/pietto/_project/project_sql_emission_paired.py`, 569 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

/// py: `_project/project_sql_emission_paired.py:58`
pub const FORMS: &[(&str, &str, &str, i64)] = &[
    (
        "9e74ea22bb430348248b9b5dc0ef1c38f4c829020dd6015cd6e4703d0efb71a2",
        "04387d1f0036bec34c49dbf283841b3740c5acc9783987459b15fd2566f125a7",
        "ece6d96ec01710452e751bded39da4c75aca195793fa056a2e6817c74130fd74",
        324,
    ),
    (
        "432e21a98ca1d781df1810c46e769404fd94a1fd1aa99ae7bc8c88490669da83",
        "bdc484a6bde767f263ac84291765a56cf9926a1a849a742cfa3b46188d674eaa",
        "0c8242877a91b2be7b0fbfb4cc855ea505983c675719e6c2619756ce8f60b7d7",
        273,
    ),
    (
        "40ed6ecb83301498a5a7e5ea21ec9a44d51c53bfa14d53faefd645ead2ca68c6",
        "72a29d6b8bc61f2bd0258601037240310c6a7f0e20029a8822b6d9ca4acb57cf",
        "2a865393b1dac80e5bef3254dfe253d540521f32b2ce28ee200595d3bd0ebb9f",
        400,
    ),
    (
        "7f14a6a0bad8ddfd6644de455f43a9ee40c7a2f8fd2cc5c132bcb8285a276a97",
        "ceb4cc6bcfc77a5817464db9be6b273916e49a8f78c29d93569aad264d8349fb",
        "4e52280d2a85a572168201774ea7eed294e3a812e278a3711a75b67108c1287d",
        244,
    ),
    (
        "811486a36f578a810489f1df7ee086afabce5701d5fe8446bccbeee94bda285c",
        "d5628848ca30cc9d84ae8f49d7ac0363c898502fce64a2f532f87eb9f07ade7e",
        "5c8465ac3d7bb9eec20999a74d8d223ff672b0f7c85cbbef4835515b6274e247",
        261,
    ),
    (
        "436e0b08564b3324fb70e675474a9fce514452549f5e7f9f0611eda51490ea34",
        "05e5c80a7b86df2a99f1b894004b813653e0ef4c4963a038860b4ff3a67823ae",
        "b80218928139e48c915505367a036dcd878a990b6601eb1b9c0315eb5e89ae62",
        231,
    ),
    (
        "de3911508cfe1d23303aa7e861e3363f3cdf44d69c011eb6435caf1ee2883daf",
        "20bf9012ca0cae87d5708529d4007bcc060a8554d56f77c21d52759aadf71e5d",
        "101a7c578cb380ecaf06648523cc2f30e5c0be3d7071e5981634679e2db4f4ab",
        200,
    ),
    (
        "5adfa74a35a6dd0ec935c99ec81415a52c33e25f6c3577c0b7feec7cd3c67524",
        "d0f2bbf5b730b9f70eb80ae780a756bc1f602d30f3ed6d574f892a3be3927a86",
        "215da21f96f9346560072783a72acfa6dcdbfe9462162b36d149e92bd6ec141f",
        207,
    ),
    (
        "a79412e1f82795e327940e49a3dc3060aa87ffe0fecb41e21145e40cc1025494",
        "5e2086cb34cbc57578302c4909f1006612dee675aada25613f01bca086a32bde",
        "8f06627b7ffe33783597e907aec10cead021997d047c7052a232ec505527442a",
        208,
    ),
    (
        "cdd8cffc59776430ff0af07d1a9f9900924e7ef3585bd9a7c83896bc86cfd4a4",
        "7a7d9b6ddbf9bb8d0db9bb9ee81ed48f490a0bf3c1e1665343fd675149b464ae",
        "8bfc2193ad925bedc5eb4208405b1e3e5a028e325effba460a77fc22573a30eb",
        189,
    ),
    (
        "c8cff8bd5d5e451001493d8c28fb84162ef8e9f8bf7a27eff53079059cad8bde",
        "142d52ad17d5b6baf2a44a8b0d32f49526cdb153d87dc36cd6c18f82ebb9fc83",
        "de86612652c05e457ec911c20ad7fe91a40be91515e04f36cb874f9b0041f2f4",
        269,
    ),
    (
        "2450c149e7e9958e1d812d099f1b8d4ed07013f0af4eda5272394f5b03c26d8d",
        "1b4b8f9d3a0c37992c9137f1a5df87c924320e6815b5d87c2b45f2819fee0444",
        "841064d42d1424736f00640ab21ddf33cf453fbb7a91221ad9bed194b6329d94",
        272,
    ),
    (
        "a0852ecfce5d589a31c0301db57d2c44a3b7ff3c5a01e2dd606797b656618ba6",
        "bea589009b5b55b492b54397f7e5567f36ee3980edb2566f61e96ee7541df254",
        "4fdb3952bc52b824485085e7a2f78f31ae18bd48e8fb6d6121fcaa140335de5d",
        431,
    ),
    (
        "6f5d496f6380c0c71e81d7a65160fa17900f311b23b57a87761a4bf86940f0b4",
        "027502870da4e06e56aef5ca37b1577cf1f776dc60ca701b80db95e2686ce33b",
        "d4f0b198b0b2ddb72b744d8ef2fe2ab316dc0be77eae8cc61e3b337fb844a17a",
        418,
    ),
    (
        "44c054b3cd6bf99fb7ce49e2d378b4227b915e678fbc92bbecb03e20b45dc37d",
        "18b4efe0b94c4c2402877a1771a923114fc0a780e27cb88a6715f5a04ba15148",
        "ece468bbccbc6cabef3203e3474b4b0523014368b8714ce544848346d28e1a6e",
        482,
    ),
    (
        "83dfc6a6161a7903a96c1a0a621f26e1a6f4bcbced44636505434a28c7d0949b",
        "11d908f358e6ceea85dc7395edc019f54b9eaf74ccce6e9c188c5e411c5784b0",
        "0995a3c402c6c3cee26fb948b4ad89d851afb4c7464ded238cdb9cfd301313c3",
        451,
    ),
    (
        "d7124d90bbd7589a188bace72c7d93f0f5359dc37ed2807dab67e8d911084d06",
        "97079b6933f625e435c748773e941127c6b36deaa338ec53354537813c4ac969",
        "5c4960a8164bc48aa2ebaee92d4ed399762bbe5de224da5fb63813bdb0842170",
        478,
    ),
    (
        "f3998966a5c533d434db82ad99ca2658298bdcba8aaad3a8e05ffb8970f24d53",
        "b6e6ff2489fc67d757bfb8c0db3705778879c45f5171a75b15ab0c237dd6c961",
        "7c8ef0ed9b4c7700041683da5cd8cf705cc3f8e72a9b51e85c0de1c336eadece",
        630,
    ),
    (
        "6ddcc037e00caa987c24b8911a692e71c152406b72b6a1f044fad14de7f9c375",
        "1e9abf6802ef81d9b456097a6355eb58453c3d872f7dae5af0d372f39f88ab79",
        "b8091546fdc91bedc8e14e30378e2f3339e533a9a1674c30b057a3bdfc7e95e5",
        630,
    ),
    (
        "e143808797cac85ea5f59f64bba6a7fa32c7c4d5300a7f9879873c6e68326ba4",
        "8afdaf6c550937a2740756232e0f70eefee334620339015dc57b322f43f743b6",
        "c06cc387e7db44f97760a68e3935a2f407eac0851fa7986ba49a40138687081c",
        630,
    ),
    (
        "e3d129fedb662a191f2aa827177ba5a3ec3324044ca80f5cdee6cc34ae79298d",
        "2076eebf2d4ef87a861381517aea593de1939bd578788114e23c98654b99586a",
        "3c8c666974b1b9884bf36c3a61c07722f66450488811b8b38fc069b6e9e65ac5",
        630,
    ),
    (
        "9d88ef39a7e6ced91d5174307f1829dd491849075d55244ed6bcb7d8157e51b0",
        "1b7fa4c3ca2f63217b81cb3b925c552692cab8da5dc35cb9d32df93877ee7c42",
        "7a6e896ecf22bdca8f51a0016a1b7de624b6f3b00a64752b90189c12092c6d61",
        625,
    ),
    (
        "be64c446d6c1b8e8723fb5bbab1de34eb7107eb4edbcfe6cc6331fe0b4faeef0",
        "3a8a8849732fa9426245c3f9296893371708e8722180f526e8287d1bec57fb52",
        "92497eaf98acb60d8b2a8f59f3602232aa14a624a92a1296a9f835af803c7ad8",
        625,
    ),
    (
        "b36bffb9f459e223e3da4c7ec4d906bd2f209f0a5cb551df5713ead38b610460",
        "c4e9f5255664cb2a9e14ec03d36d69f23902445a483a470821b30e09c9d769fa",
        "99fe4c5b964adaa0fc637fe52dd9821a9ba1ccf5c0798782897e8a1aafa926e6",
        592,
    ),
    (
        "7b8506dcf09da96656f43a16e7ba046f7ebb5dcd9c169bd623806bba85f9c8e0",
        "51a40a473376ccd45b7812019ff5e4b1e6bb013dab00a401f616dbfd3b64c1d6",
        "4db0b7a403a9f10006c3a801ea7c0e9d59a5829178c218041a0898ee3aa86285",
        671,
    ),
    (
        "9e7d1fb88b9e65b948ea35255b45434d97507c3c5d82af0c55bc5dcb0914cb82",
        "e92aa118987797dd593e56eaa6abefc404abf922c0d72f68b21fd46c8b1aabdf",
        "274cf13859783451bea8f887a4a6475d41e86ca91e29f391debbe51126df9cdd",
        239,
    ),
    (
        "370e882c81a854a31964bb370c3d9a8f8a8bd28d98351113d7a65ce0b411fd72",
        "a22efc077fc1dfc4bc1d81bdb674d892a0d69b5371be730ea6024a4f5aa004cc",
        "8df5726de8c7c52e618bed46a4ad62b2d1b59c89f2226c466769c833229dd1d9",
        154,
    ),
    (
        "32c7063dfc261f7a25026d0a83a70b18a47a15337eb9ffc3601de17617823b01",
        "d74f6ba0b14b04a10b9ab352e43464f9b5396faa5b68778b3846fd5f3f4b7086",
        "ef3974b8d111ff425d048e8553be1497d626fc52f6677dd25c3862ec8847ee11",
        184,
    ),
    (
        "6e43ebcc66430199692e91fa47626d136a892e9d481ef216b86bf76a1c436fa7",
        "8eebe70498ba3932c8a2a9060c62d0222f8f7fb94e83ea571e3a47a4438c66da",
        "f7a95c1f54dc670055255e1c7e4f1e4a7eec7741274d744362505802fd33eacd",
        372,
    ),
    (
        "e85faf2ccfc2686eeb8ea2ce100a088df99d112e5438f742e94f3bd81b473ac2",
        "4de1e6acd6d0f00d68c64aa8aa5037f6a746d1bec013a18933768bfb6e914274",
        "71008d02aaa1a763bf12874600e89f07218c6d65991b6cc02814e4cf529d1a31",
        372,
    ),
    (
        "543f18dfe3438701e53cda050739dc62d7777d0669ad6e37ff8708283ea1c6e1",
        "58583d9d3e705bd09299c0d752586af5af05ba0d20e523e4c5d6372d78b7ad3b",
        "46a278ed9c417b1eca38cfd9eb3dd0544885d81d43b9d8f2ad81ea715ff5f63f",
        437,
    ),
    (
        "8260af7bb423fe7e41cfd2ec7cf4c1fc858245b18873851c396172805a71dec5",
        "a9197853110bed0c152a03f7af47a90de532aac1666b9e6861f459ed619e649d",
        "a66c32d9ddd99645754c4fc57dfc7e9af968e48d161d9bf445d1987461f7dfed",
        459,
    ),
    (
        "40caa1266a743e2166d5e465c814b9e1a285b43f51af8209215aa8dd5e0e8235",
        "635ecfed70203720d8c72120d91f9e6b8eb10edf4ec86db43e0a8e5fd596a4ce",
        "4c1b533af76d474f1a5ac2b18837e5446e022083f33a8ba6c0f6f72e71d3a8e2",
        117,
    ),
    (
        "dd72417b56ca73af70976f74e9926c94b0401777c43a8ff331c097078156c4de",
        "b93d96a4e3af14008a33f6aa991193ac4ac3d35e0e8ad7aee975efc23917ff55",
        "c1c250e4054a6133795c8a6bc7b9a22f3d228433c03eaa387784f3e6e97029bc",
        117,
    ),
    (
        "579d8056f7ec143916478971f98fa1e5e9c6e36cc52068da7092d8ed8f42c1b1",
        "9cd78230f2251c8fcf79ca9a04f62c138d7aa6f531d6d1c852d1dd6b99ab0ba9",
        "07c541e3d347657cb9d18afca6a59083b4d8134a2f18a4c3c0055c236243c5bb",
        117,
    ),
    (
        "23ce96aab770f86ce902246df54a059549278c0a5b3d11fbd7cafdda50e389d0",
        "19e4d10075ac7bbd6174f84d7fb8d93c4ef72051f59d7e43006c167166e6c5c1",
        "9eaee2c133f7f2cacdf0e31c020aea8f456d3f55f8ee47b00ae30ccd22e38c06",
        117,
    ),
    (
        "f7038e7f1df3dd0cecb790ddab82201a6f5c8c75f0024b57c8f0dcd348e1ab9f",
        "30dd692a4b854caab4dce7dc271abf30383e6fc7a4b055ca23deef1f76cbfd55",
        "d76f7daeb94d9731a781720ce31293ac64cce75b65d73d98acdf089e9fa6e8e3",
        143,
    ),
    (
        "4da70bfc7f35f473807a539183766f4534e936fdbd759e71a645b5c567f91415",
        "30dd692a4b854caab4dce7dc271abf30383e6fc7a4b055ca23deef1f76cbfd55",
        "e25b79a6d443fbad47cce5e226d9e1d1a18745c713a7a924b26148e5f1b99f30",
        143,
    ),
    (
        "8390f4777f5452d51c383ba1837dff381258719d9752c6dd81eccf8af658ba31",
        "252f666e6107df6ede389eaa68a64de8312a20dd522411a068094a1bf0c09a9a",
        "08c1f1eba0d7676dc2decbccdb2bb52391163b9da7174083e53ad6edfd924ce9",
        114,
    ),
    (
        "0912b7609fc4355bbcddd38e2de4bbfc61113c30d342130a1554f4dfb2e58ed1",
        "252f666e6107df6ede389eaa68a64de8312a20dd522411a068094a1bf0c09a9a",
        "85b92a0f414c0c10ae4e6c1e6a2ea3cda56833cfa8f59351c9144da1ab19193b",
        114,
    ),
    (
        "23c7862c63c2e694d337e2d1c76ea45411598636295bd303bcec494396cff17d",
        "28ad5a297191a8169e421e731e8a043333fd0b59446ea619a1f0ef0e1aca1b15",
        "f8224592f0a543449ee50bbff134685ad4b931dd0e19c03def959d8fb1a5b7ec",
        116,
    ),
    (
        "32c4a9183f17dbfadb7a3a9757d4aedfeb6a38c5718c3588e03bd4733ff386d1",
        "7937bcc9dce925e64edaad9549a3feb27aa0573cb15667f003c2d55bec7d21a0",
        "6f423f9af60f056a6fee9fa43e747a174562c61349e07eec70649446537e9e43",
        109,
    ),
    (
        "ca89406b07efe4d0ec0af577a2fa622b55ba6031e66069ea9f9d252d323b2d40",
        "1206701156d08579ec57c4c761c27565832dceb52c29835a725154f9ff011adf",
        "79192e9e3a9252634d8b4f647bf50f1292496d4210152a3f30f6dbf293b75974",
        109,
    ),
    (
        "81446c3a1667dfc78a5d174195a12d7aa4cfb161ee835c8a0441ba1ea6488703",
        "da93d68cf6329024336d679189e97d2baa9d419c7a072c9e8e91e4279d94487d",
        "8d280ca7c9d7d6e269feca8a074cd70692ff6512a642fb44bd601021341a43a4",
        119,
    ),
    (
        "8e4f5b3b5785d988e7f7dde8e2613f4339d26cf4eef2c25d853bf1b8c791c963",
        "30dd692a4b854caab4dce7dc271abf30383e6fc7a4b055ca23deef1f76cbfd55",
        "7bee64d8ac28d5a2554052992157cfe9a09a24d4061ddd01c73476460303d803",
        149,
    ),
    (
        "97645bb9440b43f361b53030cbdcaf96d818eeae6db6b3083e332ddbef11c8c9",
        "252f666e6107df6ede389eaa68a64de8312a20dd522411a068094a1bf0c09a9a",
        "cd6d8a077228289c9e1cc9747f756c7c5227b7ea62b6bbcd759294661e944ff5",
        114,
    ),
];

/// py: `_project/project_sql_emission_paired.py:336`
pub const _S16_FIXED: &[&str] = &[
    "shape", "source", "query", "from", "select", "window", "order", "by", "lag", "lead", "mysql",
    "table", "Int", "Bool", "Text", "Decimal", "Float", "None",
];

/// py: `_project/project_sql_emission_paired.py:342`
/// Per slice: its forms and its keywords (S08's are S16's and its own).
pub const SLICES: &[(std::ops::Range<usize>, &[&str])] = &[
    (0..3, _S16_FIXED),
    (
        3..6,
        &[
            "shape", "source", "query", "from", "select", "group", "by", "sum", "for", "in", "if",
            "all", "any", "unique", "mysql", "table", "Int", "Bool", "Text", "Decimal", "Float",
            "None",
        ],
    ),
    (
        6..17,
        &[
            "shape",
            "source",
            "query",
            "from",
            "select",
            "window",
            "order",
            "by",
            "lag",
            "lead",
            "mysql",
            "table",
            "Int",
            "Bool",
            "Text",
            "Decimal",
            "Float",
            "None",
            "count",
            "min",
            "max",
            "partition",
            "between",
            "preceding",
            "and",
            "current",
            "row",
            "let",
            "group",
            "qualify",
            "inner",
            "join",
            "on",
            "Timestamp",
            "Date",
            "UUID",
        ],
    ),
    (
        17..28,
        &[
            "shape",
            "source",
            "query",
            "table",
            "from",
            "let",
            "left",
            "inner",
            "join",
            "on",
            "group",
            "by",
            "select",
            "count_distinct",
            "unique",
            "mysql",
            "Int",
            "Bool",
            "Text",
            "Decimal",
            "Float",
            "None",
        ],
    ),
    (
        28..32,
        &[
            "shape",
            "source",
            "query",
            "from",
            "where",
            "let",
            "left",
            "inner",
            "join",
            "on",
            "group",
            "by",
            "select",
            "count",
            "count_distinct",
            "lower",
            "trim",
            "len",
            "def",
            "return",
            "if",
            "else",
            "unique",
            "mysql",
            "table",
            "Int",
            "Text",
            "None",
        ],
    ),
    (
        32..46,
        &[
            "shape", "source", "query", "table", "from", "select", "mysql", "Int", "Bool", "Text",
            "Decimal", "Float", "None",
        ],
    ),
];

/// py: `_project/project_sql_emission_paired.py:383`
/// `_NAME.fullmatch(part)`: `(?!__pietto)[A-Za-z_][A-Za-z0-9_]{0,62}`, ASCII, ignoring case.
pub fn _name(part: &str) -> bool {
    let bytes = part.as_bytes();
    (1..=63).contains(&bytes.len())
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
        && !(bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"__pietto"))
}

/// py: `_project/project_sql_emission_paired.py:386`
/// `_TOKEN.sub(token, text)` (`_module`'s substitution), scanned by hand: a `mysql.table(`
/// locator string (its text a name of kind L), any other string, the frame keyword `rows`
/// before ` between `, or a word (`[^\W\d]\w*`, Unicode) that is a name unless it is in `fixed`.
pub fn _token_sub(text: &str, names: &mut _Names, fixed: &[&str]) -> String {
    let word = |c: char| pyvalue::unicode::is_re_word(c as u32);
    let digit = |c: char| pyvalue::unicode::is_re_digit(c as u32);
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let locator: Vec<char> = "mysql.table(".chars().collect();
    while i < n {
        if cs[i] == '"' {
            if i >= locator.len() && cs[i - locator.len()..i] == locator[..] {
                let mut j = i + 1;
                while j < n && !matches!(cs[j], '"' | '\\' | '\n') {
                    j += 1;
                }
                if j < n && cs[j] == '"' {
                    let name: String = cs[i + 1..j].iter().collect();
                    out.push('"');
                    out.push_str(&names.__call__("L", &name));
                    out.push('"');
                    i = j + 1;
                    continue;
                }
            }
            let mut j = i + 1;
            let end = loop {
                match cs.get(j) {
                    Some('"') => break Some(j + 1),
                    Some('\\') if cs.get(j + 1).is_some_and(|c| *c != '\n') => j += 2,
                    Some('\\' | '\n') | None => break None,
                    Some(_) => j += 1,
                }
            };
            if let Some(end) = end {
                out.extend(&cs[i..end]);
                i = end;
                continue;
            }
        }
        if cs[i..].starts_with(&[
            'r', 'o', 'w', 's', ' ', 'b', 'e', 't', 'w', 'e', 'e', 'n', ' ',
        ]) {
            out.push_str("rows");
            i += 4;
            continue;
        }
        if word(cs[i]) && !digit(cs[i]) {
            let mut j = i + 1;
            while j < n && word(cs[j]) {
                j += 1;
            }
            let token: String = cs[i..j].iter().collect();
            if fixed.contains(&token.as_str()) {
                out.push_str(&token);
            } else {
                out.push_str(&names.__call__("N", &token));
            }
            i = j;
            continue;
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

/// py: `_project/project_sql_emission_paired.py:389`
/// `_QUOTED.sub(f, text)` for `` `(?:[^`]|``)*` ``, scanned by hand (backtracking included:
/// an unclosed run ends at its last doubled backtick).
pub fn _quoted_sub(text: &str, mut f: impl FnMut(&str) -> String) -> String {
    let cs: Vec<char> = text.chars().collect();
    let n = cs.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        if cs[i] == '`' {
            let (mut j, mut last_double) = (i + 1, None);
            let end = loop {
                match (cs.get(j), cs.get(j + 1)) {
                    (Some('`'), Some('`')) => {
                        last_double = Some(j);
                        j += 2;
                    }
                    (Some('`'), _) => break Some(j + 1),
                    (Some(_), _) => j += 1,
                    (None, _) => break last_double.map(|d| d + 1),
                }
            };
            if let Some(end) = end {
                let matched: String = cs[i..end].iter().collect();
                out.push_str(&f(&matched));
                i = end;
                continue;
            }
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

/// py: `_project/project_sql_emission_paired.py:390`
pub const _COMPILED_NAMES: &[(&str, &[&[&str]])] = &[
    ("source", &[&["namespace", "S"], &["name", "R"]]),
    ("field", &[&["label", "N"], &["column", "C"]]),
    ("declaration", &[&["module", "M"], &["label", "N"]]),
    ("output", &[&["label", "N"]]),
    ("port", &[&["label", "N"]]),
    ("parameter", &[&["label", "N"]]),
];

/// py: `_project/project_sql_emission_paired.py:401`
/// `with closed(): body()`: read every statement as main does (`rows.AS_MAIN`).
pub fn closed<T>(body: impl FnOnce() -> T) -> T {
    use crate::_project::project_sql_emission_rows::{AS_MAIN, RECOVERY_PROFILE};
    struct Reset(bool, bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            AS_MAIN.set(self.0);
            RECOVERY_PROFILE.set(self.1);
        }
    }
    let _reset = Reset(AS_MAIN.replace(true), RECOVERY_PROFILE.replace(true));
    body()
}

/// Whether a statement of this profile holds a form that `0.1.11` refused and that no law of the
/// profile does (D77.67): numbers of two types beside each other, a query that `window_stages`
/// splits, a computed Decimal that DISTINCT or a set compares, and a Duration or an Instant. R2
/// takes the first three alone, as docs/execution.md says (the R2 boundary), but none beside a call,
/// a conditional, a list, a range or a `not`. It never takes a Duration, an Instant or a set of
/// Decimals of two sizes, nor a number with a point, a Float in `0.1.11`, where that refused a
/// Float: in an equality of two reads or as a key.
pub fn refused_since(
    artifact: &crate::_project::project_sql_emission::EmissionArtifactBase,
) -> bool {
    use crate::_project::project_sql_emission_ast::{
        RowColumn, Unit, ValueRoot, row_value_roots, statement_units,
    };
    use crate::_project::project_sql_emission_joins::JoinOutput;
    use crate::_project::project_sql_emission_rows::{
        self as rows, PlanRef, RowValue, StageColumn,
    };
    use crate::py::ResultColumnOrResultGroupColumn as ResultColumn;
    use crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Query;
    use pietto_ast::ast_nodes::{LiteralValue, SetOperationKind, SetOperationQuantifier};
    use pietto_plan::_project::project_sql_emission_parameters::{Original, value_nodes};
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as PlanExpr;
    use pietto_plan::_project::project_sql_plan_reads::edges;
    use pietto_semantic::semantic::window_stages::is_window_stage;
    use std::{collections::HashMap, sync::Arc};

    let Ok(plan) = artifact.request.plan() else {
        return true;
    };
    let timed = |tag: &str| matches!(tag, "Duration" | "Instant");
    // No expression names the field of a source that a window or a set reads.
    let relations = plan.bindings.definitions.iter().map(|d| &d.r#ref);
    let outputs = plan.all_exports.iter().map(|port| &port.r#ref);
    let read = edges(&plan, None).read(relations.chain(outputs), |_| false);
    if (plan.expressions.iter()).any(|value| rows::value_tag(value).as_deref().is_some_and(timed))
        || (plan.source_ports.iter()).any(|port| {
            read.contains(&port.r#ref) && timed(&port.field.evidence.resolved_type.name)
        })
    {
        return true;
    }
    if matches!(artifact.ast, Query::SQLSelect(_)) {
        return false;
    }
    let ast = &*artifact.arena;
    let units = statement_units(ast, &artifact.ast);
    let nodes: Vec<RowValue> = (row_value_roots(units).iter())
        .flat_map(|root| match root {
            ValueRoot::Value(value) | ValueRoot::Again(value) => rows::value_nodes(value),
            ValueRoot::Window(_) => Vec::new(),
        })
        .collect();
    let beside = |node: &RowValue| match node {
        RowValue::SQLOperation(item) => match item.kind.as_str() {
            "arithmetic" | "logical" | "null_test" | "sign" => false,
            "comparison" => (item.operands.iter())
                .any(|operand| rows::read_as_float(ast, "mysql", item, operand)),
            // A page has the JOIN that a `not any(...)` stands for.
            "not" => !matches!(item.operands[..], [RowValue::SQLBlockRead(_)]),
            _ => true,
        },
        RowValue::SQLListOperation(_) => true,
        _ => false,
    };
    // What a Decimal column holds: a number with a point, which was a Float in `0.1.11`, or a
    // computed Decimal; no entry for one that a field, an aggregate or a window gives.
    #[derive(Clone, Copy, PartialEq)]
    enum Holds {
        Point,
        Computed,
    }
    let is_decimal = |value: &RowValue| rows::realization_of(ast, value, "mysql").tag == "Decimal";
    // The value and each Decimal that gives it its digits: none that only a condition reads.
    let given = |value: &RowValue| {
        let mut nodes = vec![value.clone()];
        let mut at = 0;
        while let Some(node) = nodes.get(at) {
            if let RowValue::SQLOperation(item) = node {
                let operands = item.operands.clone();
                nodes.extend(operands.into_iter().filter(is_decimal));
            }
            at += 1;
        }
        nodes
    };
    // Whether a value takes a Decimal other than a number with a point. Each Decimal of a `scalar`
    // read counts as one: R2 refuses its query in any case.
    let reads = |held: &HashMap<PlanRef, Holds>, value: &RowValue| {
        given(value).iter().any(|node| {
            let own = match node {
                RowValue::SQLStageReference(read) => {
                    held.get(&read.column.terminal) != Some(&Holds::Point)
                }
                RowValue::SQLBlockRead(_) => true,
                _ => false,
            };
            own && is_decimal(node)
        })
    };
    // Of each unit after what it reads, and whether DISTINCT or a set compares a computed Decimal.
    let (mut held, mut compared): (HashMap<PlanRef, Holds>, _) = (HashMap::new(), false);
    for unit in units {
        let of = |read: &StageColumn| held.get(&read.terminal).copied();
        let point = |read: &StageColumn| of(read) == Some(Holds::Point);
        let holds = |value: &RowValue| {
            if is_decimal(value) && !reads(&held, value) {
                return Some(Holds::Point);
            }
            let computed = given(value).iter().any(|node| match node {
                RowValue::SQLStageReference(read) => of(&read.column) == Some(Holds::Computed),
                RowValue::SQLOperation(_) => is_decimal(node) && reads(&held, node),
                _ => false,
            });
            computed.then_some(Holds::Computed)
        };
        let found: Vec<(&Arc<StageColumn>, Option<Holds>)> = match unit {
            Unit::Row(body) => (body.columns.iter())
                .map(|column| {
                    let holds = match column {
                        RowColumn::Value(c) => holds(&c.value),
                        RowColumn::AggregateValue(c) => (c.argument.as_ref().and_then(holds))
                            .filter(|holds| *holds == Holds::Point),
                        RowColumn::Window(c) => (c.arguments.iter())
                            .find_map(|argument| argument.read.as_ref())
                            .and_then(|read| point(read).then_some(Holds::Point)),
                        column => column.copied().and_then(of),
                    };
                    (column.column(), holds)
                })
                .collect(),
            Unit::Result(body) => (body.columns.iter())
                .filter_map(|column| match column {
                    ResultColumn::ResultColumn(c) => Some((&c.column, of(&c.read))),
                    ResultColumn::ResultGroupColumn(_) => None,
                })
                .collect(),
            Unit::Join(body) => (body.columns.iter())
                .filter_map(|column| match column {
                    JoinOutput::Column(c) => Some((&c.column, of(&c.read))),
                    _ => None,
                })
                .collect(),
            // Its operands all hold a number with a point, or none does: see below.
            Unit::Set(body) => (body.columns.iter())
                .map(|c| (&c.column, c.inputs.iter().find_map(|read| of(read))))
                .collect(),
            Unit::Values(_) => Vec::new(),
        };
        // MySQL's SQL can name a column that no relation reads (`written_units`).
        let own = (found.iter()).filter_map(|(column, _)| column.realization.as_ref());
        if own.into_iter().any(|own| timed(&own.tag)) {
            return true;
        }
        let found: Vec<(PlanRef, Holds)> = (found.into_iter())
            .filter(|(column, _)| (column.realization.as_ref()).is_some_and(|r| r.tag == "Decimal"))
            .filter_map(|(column, holds)| Some((column.terminal.clone(), holds?)))
            .collect();
        let any = |kind| found.iter().any(|(_, holds)| *holds == kind);
        let compares = match unit {
            Unit::Set(_) => true,
            Unit::Result(body) => body.distinct.is_some(),
            _ => false,
        };
        // 0.1.11 refused a Float as a key and a set of Decimals of two sizes.
        let refused = match unit {
            Unit::Row(body) => body.columns.iter().any(|column| match column {
                RowColumn::AggregateKey(c) => point(&c.read),
                RowColumn::AggregateValue(c) => {
                    c.distinct
                        && (c.argument.iter().chain(&c.extra_arguments))
                            .any(|value| holds(value) == Some(Holds::Point))
                }
                RowColumn::Window(c) => {
                    (c.specification.partitions.iter()).any(|(_, read)| point(read))
                        || (c.specification.orders.iter()).any(|order| point(&order.read))
                }
                _ => false,
            }),
            Unit::Set(body) => {
                let all = (body.kind, body.quantifier)
                    == (SetOperationKind::Union, SetOperationQuantifier::All);
                !all && any(Holds::Point)
                    || body.columns.iter().any(|column| {
                        let sizes: Vec<_> = (column.inputs.iter())
                            .filter_map(|read| Some((read, read.realization.as_ref()?)))
                            .filter(|(_, own)| own.tag == "Decimal")
                            .map(|(read, own)| {
                                (!point(read)).then_some((&own.storage, &own.domain))
                            })
                            .collect();
                        sizes.windows(2).any(|pair| pair[0] != pair[1])
                    })
            }
            _ => compares && any(Holds::Point),
        };
        if refused {
            return true;
        }
        compared |= compares && any(Holds::Computed);
        held.extend(found);
    }
    let number = |value: &RowValue| {
        // A literal has the type that it is written in.
        let constant = rows::constant_of(value);
        if let Some(leaf) = constant
            .as_ref()
            .and_then(|value| value_nodes(value).last().cloned())
            && let Original::Expression(PlanExpr::ProjectSQLLiteral(literal)) = leaf.original()
        {
            let tag = match ast.get(literal.expression).value {
                LiteralValue::Int(_) => "Int",
                LiteralValue::Float(_) | LiteralValue::Decimal(_) => "Float",
                _ => "",
            };
            return (tag.to_owned(), None);
        }
        let own = rows::realization_of(ast, value, "mysql");
        if own.tag == "Decimal" && !reads(&held, value) {
            return ("Float".to_owned(), None);
        }
        (own.tag.clone(), rows::_decimal_parameters("mysql", &own))
    };
    let two_types = |operands: &[RowValue]| {
        let numbers: Vec<_> = (operands.iter().map(number))
            .filter(|(tag, _)| ["Int", "Decimal", "Float"].contains(&tag.as_str()))
            .collect();
        numbers.windows(2).any(|pair| pair[0] != pair[1])
    };
    let later = |node: &RowValue| match node {
        RowValue::SQLOperation(item) => match item.kind.as_str() {
            "arithmetic" | "cast" => false,
            "scalar_call" => {
                let one = ["coalesce", "max", "min", "nullif", "same_value"];
                (item.original.callee_name()).is_some_and(|name| one.contains(&name))
                    && two_types(&item.operands)
            }
            _ => two_types(&item.operands),
        },
        RowValue::SQLListOperation(list) => two_types(&list.operands),
        _ => false,
    };
    // Such as one with a `not` in `having`.
    let split = (plan.blocks.iter())
        .any(|block| is_window_stage(&block.selected.owner().identity.declared_name));
    // 0.1.11 refused an equality of two Floats that each read a row.
    let floats = |operands: &[RowValue]| {
        rows::compares_rows(operands) && operands.iter().all(|value| number(value).0 == "Float")
    };
    let equal = |node: &RowValue| match node {
        RowValue::SQLOperation(item) => {
            (match item.kind.as_str() {
                "comparison" => matches!(item.original.operator(ast), Some("==" | "!=")),
                "membership" => true,
                "scalar_call" => item.original.callee_name() == Some("same_value"),
                _ => false,
            }) && floats(&item.operands)
        }
        _ => false,
    };
    if nodes.iter().any(equal) {
        return true;
    }
    nodes.iter().any(beside) && (split || nodes.iter().any(later) || compared)
}

/// py: `_project/project_sql_emission_paired.py:410`
/// Names by kind in order of first use; `valid` once every one is a name.
#[derive(Debug)]
pub struct _Names {
    pub seen: indexmap::IndexMap<(String, String), String>,
    pub folded: std::collections::HashMap<(String, String), usize>,
    pub valid: bool,
}
impl _Names {
    /// py: line 415
    pub fn new() -> Self {
        Self {
            seen: indexmap::IndexMap::new(),
            folded: std::collections::HashMap::new(),
            valid: true,
        }
    }
    /// py: line 418
    pub fn __call__(&mut self, kind: &str, name: &str) -> String {
        let key = (kind.to_owned(), name.to_owned());
        if let Some(seen) = self.seen.get(&key) {
            return seen.clone();
        }
        let parts: Vec<&str> = if kind == "M" {
            let cut: String = {
                let count = name.chars().count();
                name.chars().take(count.saturating_sub(7)).collect()
            };
            let ok = name.ends_with(".pietto") && {
                let parts: Vec<&str> = cut.split('.').collect();
                parts.len() == 1 && parts.iter().all(|p| _name(p))
            };
            self.valid &= ok;
            Vec::new()
        } else {
            name.split('.').collect()
        };
        if kind != "M" {
            self.valid &=
                parts.len() == if kind == "L" { 2 } else { 1 } && parts.iter().all(|p| _name(p));
        }
        let count = self.seen.keys().filter(|(k, _)| k == kind).count();
        let lower = pyvalue::unicode::lower(&pyvalue::PyStr::from(name));
        let lower = lower.as_str().expect("str").to_owned();
        let first = *self.folded.entry((kind.to_owned(), lower)).or_insert(count);
        let twin = if first == count {
            String::new()
        } else {
            format!("~{first}")
        };
        let value = format!("\0{kind}{count}{twin}\0");
        self.seen.insert(key, value.clone());
        value
    }
}

/// py: `_project/project_sql_emission_paired.py:435`
pub fn _module(text: &str, names: &mut _Names, fixed: &[&str]) -> String {
    let lines: String = text
        .split('\n')
        .filter(|line| !line.is_empty())
        .flat_map(|line| [line, "\n"])
        .collect();
    _token_sub(&lines, names, fixed)
}

/// py: `_project/project_sql_emission_paired.py:447` (ported)
/// None where Python raises (the reader then finds no form).
/// shortcut: strict UTF-8 (a BOM dropped), not json's UTF-16/32 detection or surrogatepass; accepted bytes are canonical UTF-8.
pub fn _contract(raw: &[u8], names: &mut _Names) -> Option<String> {
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    contract_text(std::str::from_utf8(raw).ok()?, names)
}

/// `_contract` of a str (`json.loads(str)`: a leading BOM is an error).
pub fn contract_text(text: &str, names: &mut _Names) -> Option<String> {
    use pyvalue::json::{Key, Value};
    let mut document = pyvalue::json_read::loads(
        &pyvalue::PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .ok()?;
    fn member<'a>(value: &'a mut Value, key: &str) -> Option<&'a mut Value> {
        match value {
            Value::Object(pairs) => pairs
                .iter_mut()
                .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
                .map(|(_, v)| v),
            _ => None,
        }
    }
    // `for item in value`: a list's items; an empty str or dict has none; another
    // str or dict yields strs, which the loop body cannot index by str.
    fn each(value: &mut Value) -> Option<&mut [Value]> {
        match value {
            Value::Array(items) => Some(items),
            Value::Object(pairs) if pairs.is_empty() => Some(&mut []),
            Value::Str(s) if s.as_str() == Some("") => Some(&mut []),
            _ => None,
        }
    }
    fn rename(value: &mut Value, key: &str, kind: &str, names: &mut _Names) -> Option<()> {
        let slot = member(value, key)?;
        let Value::Str(name) = slot else {
            return None;
        };
        let renamed = names.__call__(kind, name.as_str()?);
        *slot = Value::Str(pyvalue::PyStr::from(renamed.as_str()));
        Some(())
    }
    for source in each(member(&mut document, "sources")?)? {
        member(source, "selector")?;
        member(source, "relation")?;
        rename(member(source, "selector")?, "module", "M", names)?;
        rename(member(source, "selector")?, "name", "N", names)?;
        rename(member(source, "relation")?, "namespace", "S", names)?;
        rename(member(source, "relation")?, "name", "R", names)?;
        for field in each(member(source, "fields")?)? {
            rename(field, "name", "N", names)?;
            rename(field, "column", "C", names)?;
        }
    }
    let options = pyvalue::json::DumpsOptions {
        ensure_ascii: false,
        sort_keys: true,
        allow_nan: true,
        compact: true,
    };
    let dumped = pyvalue::json::dumps(&document, &options).ok()?;
    dumped.as_str().map(str::to_owned)
}

/// py: `_project/project_sql_emission_paired.py:463`
pub fn _form(
    column: usize,
    text: &str,
    names: &_Names,
    forms: std::ops::Range<usize>,
) -> Option<usize> {
    use sha2::Digest;
    let digest: String = sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    for index in forms {
        let form = FORMS[index];
        let want = [form.0, form.1, form.2][column];
        if want == digest {
            return names.valid.then_some(index);
        }
    }
    None
}

/// py: `_project/project_sql_emission_paired.py:471`
/// `selected` is the selected (name, kind[, literal policy]).
pub fn project_text(
    path: &str,
    source: &str,
    contract: &[u8],
    selected: &[&str],
    names: &mut _Names,
    fixed: &[&str],
) -> Option<String> {
    let mut parts = vec![
        names.__call__("M", path),
        _module(source, names, fixed),
        _contract(contract, names)?,
        names.__call__("N", selected[0]),
    ];
    parts.extend(selected[1..].iter().map(|s| (*s).to_owned()));
    Some(parts.join("\0"))
}

/// py: `_project/project_sql_emission_paired.py:486`
/// The paired form the selected statement of this project request is, or None.
pub fn project_form(
    request: &crate::_project::project_sql_emission_contract::PreparedEmission,
) -> Option<usize> {
    use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
    use pietto_project_core::_project::trusted_source::ProjectSource;
    #[cfg(feature = "forge-hooks")]
    if let Some(reader) = crate::_project::forge_hooks::hook::<fn(&str) -> Option<Option<usize>>>(
        "pairing.project_form",
    ) && let Some(answer) = reader(pietto_project_core::_project::forge_hooks::caller())
    {
        return answer;
    }
    if crate::_project::project_sql_emission_rows::AS_MAIN.with(std::cell::Cell::get)
        || request.family != "mysql"
    {
        return None;
    }
    let checked = &request.verification;
    let result = &checked.completed.semantic_result;
    let owner = &checked.selected_owner.identity;
    let [snapshot] = result.trusted_source_snapshots.as_slice() else {
        return None;
    };
    let (path, source) = match snapshot {
        ProjectSource::ProjectTrustedSourceSnapshot(s) => (s.path(), &s.source_text),
        ProjectSource::ProjectOverlaySource(s) => (s.path(), &s.source_text),
    };
    let mut selected = vec![owner.declared_name.as_str(), owner.declaration_kind.value()];
    if checked.literal_policy != ProjectSQLLiteralPolicy::PreserveLiterals {
        selected.push(checked.literal_policy.value());
    }
    if result.modules.len() != 1
        || owner.module_path != path
        // Every paired module is far shorter; this bounds each call's work.
        || source.chars().count() > 8192
    {
        return None;
    }
    // A surrogate never matches `_NAME`, so `names.valid` is false and `_form` gives None.
    let path = path.as_str()?;
    for (forms, fixed) in SLICES {
        let mut names = _Names::new();
        let text = project_text(
            path,
            source,
            &request.accepted_bytes,
            &selected,
            &mut names,
            fixed,
        )?;
        if let Some(form) = _form(0, &text, &names, forms.clone()) {
            return Some(form);
        }
    }
    None
}

/// py: `_project/project_sql_emission_paired.py:523`
/// Emitted SQL (Python's `sql.decode()`) with each quoted name numbered by its first use.
pub fn sql_text(sql: &str) -> String {
    let mut seen: indexmap::IndexMap<String, String> = indexmap::IndexMap::new();
    _quoted_sub(sql, |quoted| {
        let next = format!("`{}`", seen.len());
        seen.entry(quoted.to_owned()).or_insert(next).clone()
    })
}

/// py: `_project/project_sql_emission_paired.py:529`
pub fn sql_form(sql: &str, form: usize) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(reader) =
        crate::_project::forge_hooks::hook::<fn(&str, usize) -> Option<bool>>("pairing.sql_form")
        && let Some(answer) = reader(sql, form)
    {
        return answer;
    }
    _form(1, &sql_text(sql), &_Names::new(), form..form + 1) == Some(form)
}

/// py: `_project/project_sql_emission_paired.py:535`
/// A bundle's records in order, names and source places aside; None where Python raises.
pub fn compiled_text(
    records: &pietto_project_base::_project::project_compiled_schema::Records,
    names: &mut _Names,
) -> Option<String> {
    use pietto_project_base::_project::project_compiled_schema::{self as schema, Value};
    let options = pyvalue::json::DumpsOptions {
        ensure_ascii: false,
        ..Default::default()
    };
    let mut lines = Vec::new();
    for record in records.values() {
        let kind = record.address.kind.as_str();
        let mut values = record.values.clone();
        let mut slots: &[&[&str]] = _COMPILED_NAMES
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(&[], |(_, slots)| slots);
        if kind == "port" {
            let Value::Address(owner) = record.get("owner").ok()? else {
                return None;
            };
            if !matches!(owner.kind.as_str(), "source" | "row") {
                slots = &[]; // a stage port's label is a generated name
            }
        }
        let rename = |value: &Value, kind: &str, names: &mut _Names| match value {
            Value::Str(name) => Some(Value::Str(names.__call__(kind, name))),
            // A module path that is not UTF-8 never matches `_NAME`: no paired form.
            Value::Path(path) => Some(Value::Str(names.__call__(kind, path.as_str()?))),
            _ => None,
        };
        for slot in slots {
            let (field, name_kind) = (slot[0], slot[1]);
            let position = schema::fields_of(kind)
                .and_then(|fields| fields.iter().position(|f| *f == field))?;
            let slot = values.get_mut(position)?;
            *slot = rename(slot, name_kind, names)?;
        }
        let site = if kind == "literal" {
            record
                .get("site")
                .ok()?
                .address()
                .and_then(|a| records.get(a))
        } else {
            None
        };
        if site.is_some_and(
            |site| matches!(site.get("role"), Ok(Value::Str(role)) if role == "connector"),
        ) {
            let Some(Value::Scalar(scalar)) = values.get(1) else {
                return None;
            };
            let schema::ScalarValue::Str(text) = &scalar.value else {
                return None;
            };
            values[1] = Value::Scalar(schema::Scalar {
                tag: "Text".to_owned(),
                value: schema::ScalarValue::Str(names.__call__("L", text)),
            });
        } else if kind == "requirement_origin" {
            let Value::Tuple(location) = record.get("location").ok()? else {
                return None;
            };
            let first = rename(location.first()?, "M", names)?;
            *values.get_mut(4)? = Value::Tuple(vec![first]);
        } else if kind == "target" {
            let Value::Str(contract) = record.get("contract").ok()? else {
                return None;
            };
            *values.get_mut(2)? = Value::Str(contract_text(contract, names)?);
        }
        let wire = schema::_wire(&Value::Tuple(values)).ok()?;
        let line = pyvalue::json::Value::Array(vec![
            pyvalue::json::Value::Str(pyvalue::PyStr::from(kind)),
            wire,
        ]);
        let dumped = pyvalue::json::dumps(&line, &options).ok()?;
        lines.push(dumped.as_str()?.to_owned());
    }
    Some(lines.join("\n"))
}

/// py: `_project/project_sql_emission_paired.py:560`
/// The paired form whose bundle these MySQL records are, or None.
pub fn compiled_form(
    records: &pietto_project_base::_project::project_compiled_schema::Records,
) -> Option<usize> {
    #[cfg(feature = "forge-hooks")]
    if let Some(reader) = crate::_project::forge_hooks::hook::<fn(&str) -> Option<Option<usize>>>(
        "pairing.compiled_form",
    ) && let Some(answer) = reader(pietto_project_core::_project::forge_hooks::caller())
    {
        return answer;
    }
    if crate::_project::project_sql_emission_rows::AS_MAIN.with(std::cell::Cell::get)
        || !FORMS.iter().any(|form| records.len() as i64 == form.3)
    {
        return None;
    }
    let mut names = _Names::new();
    let text = compiled_text(records, &mut names)?;
    _form(2, &text, &names, 0..FORMS.len())
}
