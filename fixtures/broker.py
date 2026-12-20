"""Restricted synthetic JSON-RPC peer for the CI desktop adapter."""
import json
import sys


def reply(message):
    print(json.dumps(dict(jsonrpc="2.0", **message)), flush=True)


for line in sys.stdin:
    message = json.loads(line)
    method, params = message["method"], message["params"]
    key = message["id"]
    if method == "initialize":
        data = {"protocolVersion": "1"}
    elif method == "trade.account_balance":
        data = [dict(currency="USD", net_assets="1500", total_cash="500",
                     init_margin="7", maintenance_margin="5", margin_call="0")]
    elif method == "trade.stock_positions":
        data = {"list": [{"stock_info": [
            dict(symbol="DEMO.US", currency="USD", quantity="10", cost_price="90"),
            dict(symbol="DEMO250207P45000.US", currency="USD", quantity="-1", cost_price="2"),
        ]}]}
    elif method == "quote.watchlist":
        data = [{"securities": [{"symbol": "INDEX.US"}]}]
    elif method == "quote.subscribe":
        assert params["fields"] == ["quote"]
        data = {"quotes": []}
    elif method == "quote.quote":
        data = [dict(symbol=t, timestamp="2025-01-10T19:55:00Z", last_done="100", prev_close="98")
                for t in params["symbols"]]
    elif method in ("quote.option_quote", "quote.calc_indexes", "quote.option_chain_expiry_date_list"):
        reply({"id": key, "error": {"code": -32000, "message": "no data"}})
        continue
    elif method == "trade.cash_flow":
        data = [dict(transaction_flow_name="Deposit", direction="In", business_time="2025-01-10T19:00:00Z",
                     balance="50", currency="USD")]
    elif method == "quote.candlesticks":
        assert params["adjust"] == "forward" and params["period"] == "day"
        data = [dict(timestamp="2025-01-10T14:30:00Z", open="91", high="102", low="90", close="99", volume=800)]
        reply(dict(id=key, result=data))
        reply(dict(method="quote.updated", params={"symbol": "DEMO.US", "last_done": "101",
                                                   "timestamp": "2025-01-10T19:57:00Z"}))
        break
    else:
        raise ValueError("unlisted method")
    reply(dict(id=key, result=data))
