use super::*;

pub fn tool_def(name: &str, description: &str, parameters: Value) -> ToolDef {
    ToolDef {
        name: name.to_string(),
        description: description.to_string(),
        parameters,
        defer: None,
    }
}

pub fn object_schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// The built-in tools' definitions, one function a row (`Tool::spec`).
pub mod defs {
    use super::*;
    // Each of the yt-dlp tools sends a request to a site the model picked,
    // so each call is a card, and the admin can take them out
    // (security-review-2026-10-06.md SR-4): the lookups too, since they
    // reach the outside as much as a download does.

    /// `run_code` (chat-code-execution-2026-09-24.md).
    ///
    /// The description is long on purpose: the container has no network and is
    /// thrown away after the call, and a model that does not know that writes
    /// `pip install` and `open('/data/...')` and then explains that the tool is
    /// broken. Saying where files come from and where they have to go is what
    /// makes the first attempt work.
    pub fn run_code(offer: &Offer) -> ToolDef {
        let save_note = if offer.liveness.deployment().sandbox().save_enabled {
            "成果物を利用者のファイルとして保存したいときだけ save_outputs=true と output_parent_path を指定してください (保存は確認待ちになります)。"
        } else {
            "このインスタンスでは成果物をファイルとして保存できません。結果は会話の中にだけ残ります。"
        };
        tool_def(
            "run_code",
            &format!(
                "Python をサンドボックスで実行し、標準出力と生成した画像を返します。\
    計算・集計・統計・日付の処理・グラフの作図など、確実な答えが要るものは推測せずこれを使ってください。\
    利用できるのは numpy / pandas / matplotlib / pillow と標準ライブラリだけです。\
    ネットワークは使えません (pip install も URL の取得も失敗します)。\
    利用者のファイルは直接開けません。読みたいファイルは input_files に / から始まる path (この会話のファイルは chat:<id>) で渡すと作業ディレクトリに置かれ、ファイル名だけで開けます (例: pd.read_csv('売上.csv'))。\
    グラフや表を見せたいときは作業ディレクトリにファイル名だけで保存してください (例: plt.savefig('chart.png'))。保存した画像はそのまま会話に表示されます。\
    入力も出力も同じディレクトリなので、絶対パスを書く必要はありません。\
    コンテナは毎回作り直されるので、前回の変数もファイルも残りません。必要な処理は 1 回のコードにまとめてください。{save_note}"
            ),
            object_schema(
                json!({
                    "code": {"type": "string", "description": "実行する Python コード全文"},
                    "input_files": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "読ませたいファイルの / から始まる path か、この会話のファイルの chat:<id>。コピーが作業ディレクトリに置かれ、ファイル名だけで開ける",
                    },
                    "save_outputs": {"type": "boolean"},
                    "output_parent_path": {"type": "string", "description": "save_outputs=true のときの保存先ディレクトリ"},
                }),
                &["code"],
            ),
        )
    }

    pub fn web_search(_: &Offer) -> ToolDef {
        web_search_tool_definition()
    }

    pub fn todo_write(_: &Offer) -> ToolDef {
        todo_tool_definition()
    }

    pub fn ask_user(_: &Offer) -> ToolDef {
        ask_user_tool_definition()
    }

    pub fn http_request(_: &Offer) -> ToolDef {
        http_request_tool_definition()
    }

    pub fn create_simulation(_: &Offer) -> ToolDef {
        create_simulation_tool_definition()
    }

    pub fn tool_search(_: &Offer) -> ToolDef {
        tool_def(
            TOOL_SEARCH_TOOL,
            "システムプロンプトの「読み込んで使うツール」の一覧から、使いたいツールの定義を読み込みます。読み込んだツールは、このターンの間、次の呼び出しから使えます。ツールの名前か、したいこと (例: 動画 ダウンロード、画像 高解像度) を query に入れてください。",
            object_schema(
                json!({
                    "query": {"type": "string", "description": "ツールの名前 (複数はスペース区切り) か、したいことを表す語"},
                }),
                &["query"],
            ),
        )
    }

    pub fn task(offer: &Offer) -> ToolDef {
        task_tool_definition(offer.delegable, offer.settings.ai_chat_max_parallel_subagents as usize)
    }
}

/// What the turn offers: the rows of the table whose switch is on, in its
/// order, then the MCP servers' tools that are not named like one of them.
/// `models`: the rows of the turn, whose row decides the rows `task` may
/// delegate to (`delegable_rows`); without them (a sub-agent's tools) there
/// is no `task`.
pub async fn build_tool_definitions(
    state: &ChatContext,
    models: Option<&TurnModels>,
    index: &ToolIndex,
) -> Vec<ToolDef> {
    let settings = state.settings.current();
    let delegable = models.map(|models| delegable_rows(models.rows(), Some(models.row()), &state.liveness)).unwrap_or_default();
    let offer = Offer::new(&settings, &state.liveness, &delegable);
    let mut tools = offered_tools(&offer)
        .into_iter()
        .map(|tool| (tool.spec().definition)(&offer))
        .collect::<Vec<_>>();
    for tool in state.chat.mcp.tool_definitions(offer.policy).await {
        let name = tool.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        if name.is_empty() || index.is_builtin_name(&name) || tools.iter().any(|def| def.name == name) {
            continue;
        }
        tools.push(ToolDef {
            name,
            description: tool.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
            parameters: tool
                .get("parameters")
                .cloned()
                .unwrap_or_else(|| json!({"type":"object","properties":{}})),
            defer: None,
        });
    }
    tools
}

pub fn native_tool_schema(tools: &[ToolDef]) -> Vec<Value> {
    tools
        .iter()
        .map(|tool| {
            json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                }
            })
        })
        .collect()
}
