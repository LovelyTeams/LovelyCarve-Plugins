//! Apple Wallet: what was paid, and the passes in it.

use lovelycarve_ios::{json, position, present, unreadable, Database, Dictionary, HOME};
use lovelycarve_plugin::{Geo, Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.transaction",
    label = "钱包交易",
    title = "{merchant} {amount} {currency}",
    icon = "icons/transaction.svg"
)]
pub struct Transaction {
    #[field(label = "时间", timeline = "payment", key)]
    time: Option<Timestamp>,
    #[field(label = "商家")]
    merchant: Option<String>,
    #[field(label = "金额")]
    amount: Option<f64>,
    #[field(label = "货币")]
    currency: Option<String>,
    #[field(label = "转账对象")]
    party: Option<String>,
    #[field(label = "备注")]
    memo: Option<String>,
    #[field(label = "地区")]
    place: Option<String>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "交易类型", hidden)]
    kind: Option<i64>,
    #[field(label = "状态", hidden)]
    status: Option<i64>,
}

pub fn transactions(run: &Run) -> Result<()> {
    let Some(database) = Database::open(run, &format!("{HOME}/Library/Passes/passes23.sqlite"))?
    else {
        return Ok(());
    };
    let sql = "SELECT rowid AS pk, * FROM payment_transaction ORDER BY transaction_date, rowid";
    database.records(run, "payment_transaction", sql, |row| {
        let text = |column| present(row.read(column));
        // Amounts are kept in ten-thousandths.
        let amount = row.read::<f64>("amount");
        Ok(Some(Transaction {
            time: row.time("transaction_date", TimeConversion::MacAbsolute),
            merchant: text("merchant_name"),
            amount: amount.map(|amount| amount / 10_000.0),
            currency: text("currency_code"),
            party: text("peer_payment_counterpart_handle"),
            memo: text("peer_payment_memo"),
            place: lovelycarve_ios::joined([text("locality"), text("administrative_area")], ", "),
            position: position(
                row.read("location_latitude"),
                row.read("location_longitude"),
                None,
            ),
            kind: row.read("transaction_type"),
            status: row.read("transaction_status"),
        }))
    })
}

#[derive(Record)]
#[record(
    id = "ios.pass",
    label = "卡券",
    title = "{issuer} {description}",
    icon = "icons/pass.svg"
)]
pub struct Pass {
    #[field(label = "发行方")]
    issuer: Option<String>,
    #[field(label = "说明")]
    description: Option<String>,
    #[field(label = "内容")]
    contents: Option<String>,
    #[field(label = "适用时间", timeline = "due")]
    relevant: Option<Timestamp>,
    #[field(label = "过期时间")]
    expires: Option<Timestamp>,
    #[field(label = "条码内容")]
    code: Option<String>,
    #[field(label = "序列号", key)]
    serial: Option<String>,
    #[field(label = "卡券类型", key, hidden)]
    kind: Option<String>,
}

const MAX_PASS: u64 = 4 << 20;

pub fn passes(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    for path in view.find(&[&format!("{HOME}/Library/Passes/Cards/*.pkpass/pass.json")])? {
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_PASS) {
            Ok(bytes) => bytes,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        let pass = json(&bytes);
        let Some(pass) = pass.as_ref().and_then(Dictionary::of) else {
            run.warn_file(&file, "INPUT_UNREADABLE", format!("{path}：不是 JSON"))?;
            continue;
        };
        // The style of the pass names the dictionary with its fields.
        let styles = [
            "boardingPass",
            "coupon",
            "eventTicket",
            "generic",
            "storeCard",
        ];
        let style = styles.iter().find_map(|style| pass.dictionary(style));
        let groups = [
            "headerFields",
            "primaryFields",
            "secondaryFields",
            "auxiliaryFields",
            "backFields",
        ];
        let fields = groups.iter().flat_map(|group| {
            let fields = style.map(|style| style.dictionaries(group));
            fields.into_iter().flatten()
        });
        let contents = fields.map(|field| {
            let value = field.text("value")?;
            Some(match present(field.text("label")) {
                Some(label) => format!("{label}：{value}"),
                None => value,
            })
        });
        let codes = pass.dictionaries("barcodes").next();
        let code = codes.or_else(|| pass.dictionary("barcode"));
        let record = Pass {
            issuer: present(pass.text("organizationName")),
            description: present(pass.text("description")),
            contents: lovelycarve_ios::joined(contents, "\n"),
            relevant: pass.time("relevantDate"),
            expires: pass.time("expirationDate"),
            code: code.and_then(|code| code.text("message")),
            serial: present(pass.text("serialNumber")),
            kind: pass.text("passTypeIdentifier"),
        };
        run.emit_from(&file, &record)?;
    }
    Ok(())
}
