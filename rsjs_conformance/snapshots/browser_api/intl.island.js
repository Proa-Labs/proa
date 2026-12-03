import { signal, bind_text, bind_conditional, read_signal_initials, signal_initial, bind_delegated_events, walk_path, hydrate, dispose_all } from "/rsjs-runtime.js";

hydrate("intlsnapshot_538f12cb", (root, __rsjs_disposers = []) => {
    const __rsjs_signal_initials = read_signal_initials(root);
    const __sig_0 = signal(signal_initial(__rsjs_signal_initials, 0, ""));
    const __sig_1 = signal(signal_initial(__rsjs_signal_initials, 1, ""));
    const __sig_2 = signal(signal_initial(__rsjs_signal_initials, 2, ""));
    const __sig_3 = signal(signal_initial(__rsjs_signal_initials, 3, ""));
    const __sig_4 = signal(signal_initial(__rsjs_signal_initials, 4, ""));
    const __sig_5 = signal(signal_initial(__rsjs_signal_initials, 5, ""));

    function __handler_0(event) {
        __sig_0.set((function(){ try { var s = String("not-a-date"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: "medium" }).format(new Date(t)); } catch (e) { return String("not-a-date"); } })());
        __sig_1.set((function(){ try { var s = String("2025-10-12garbage"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: "medium" }).format(new Date(t)); } catch (e) { return String("2025-10-12garbage"); } })());
        __sig_2.set((function(){ try { var s = String("2025-10-15"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: String("bogus") }).format(new Date(t)); } catch (e) { return String("2025-10-15"); } })());
        __sig_3.set((function(){ try { var r = new Intl.DisplayNames([String("en")], { type: String("region") }).of(String("ZZZ")); return typeof r === "string" && r.length > 0 ? r : String("ZZZ"); } catch (e) { return String("ZZZ"); } })());
        __sig_4.set((function(){ try { var n = Number(3n); return isFinite(n) ? new Intl.RelativeTimeFormat(String("en"), { numeric: "auto" }).format(n, String("fortnight")) : String(3n) + " " + String("fortnight"); } catch (e) { return String(3n) + " " + String("fortnight"); } })());
        __sig_5.set((function(){ try { var v = 19.99, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en"), { style: "currency", currency: String("NOTACURRENCY") }).format(n) : String("NOTACURRENCY") + " " + String(19.99); } catch (e) { return String("NOTACURRENCY") + " " + String(19.99); } })());
    }

    function __handler_1(event) {
        __sig_0.set((function(){ try { var s = String("2025-12-25"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: "medium" }).format(new Date(t)); } catch (e) { return String("2025-12-25"); } })());
        __sig_1.set((function(){ try { var s = String("2025-10-12T23:30:00"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: "medium" }).format(new Date(t)); } catch (e) { return String("2025-10-12T23:30:00"); } })());
        __sig_2.set((function(){ try { var s = String("2025-12-25"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: String("long") }).format(new Date(t)); } catch (e) { return String("2025-12-25"); } })());
        __sig_3.set((function(){ try { var r = new Intl.DisplayNames([String("en")], { type: String("region") }).of(String("BR")); return typeof r === "string" && r.length > 0 ? r : String("BR"); } catch (e) { return String("BR"); } })());
        __sig_4.set((function(){ try { var n = Number(7n); return isFinite(n) ? new Intl.RelativeTimeFormat(String("en"), { numeric: "auto" }).format(n, String("day")) : String(7n) + " " + String("day"); } catch (e) { return String(7n) + " " + String("day"); } })());
        __sig_5.set((function(){ try { var v = 19.99, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en"), { style: "currency", currency: String("USD") }).format(n) : String("USD") + " " + String(19.99); } catch (e) { return String("USD") + " " + String(19.99); } })());
    }

    const __node_1 = walk_path(root, [0, 0], "data-rsjs-bind", "1");
    __rsjs_disposers.push(bind_text(__node_1, () => (function(){ try { var s = String("2025-10-12"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: "medium" }).format(new Date(t)); } catch (e) { return String("2025-10-12"); } })(), []));

    const __node_2 = walk_path(root, [0, 1], "data-rsjs-bind", "2");
    __rsjs_disposers.push(bind_text(__node_2, () => (function(){ try { var s = String("2025-10-15"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { dateStyle: String("long") }).format(new Date(t)); } catch (e) { return String("2025-10-15"); } })(), []));

    const __node_3 = walk_path(root, [0, 2], "data-rsjs-bind", "3");
    __rsjs_disposers.push(bind_text(__node_3, () => (function(){ try { var s = String("2025-10-12"), d = s.slice(0, 10); if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return s; var t = d === s ? Date.parse(s + "T00:00:00") : Date.parse(s); return isNaN(t) ? s : new Intl.DateTimeFormat(String("en"), { month: "short", year: "numeric" }).format(new Date(t)); } catch (e) { return String("2025-10-12"); } })(), []));

    const __node_4 = walk_path(root, [0, 3], "data-rsjs-bind", "4");
    __rsjs_disposers.push(bind_text(__node_4, () => (function(){ try { var p = function(s){ var d = s.slice(0, 10); return /^\d{4}-\d{2}-\d{2}$/.test(d) ? (d === s ? Date.parse(s + "T00:00:00") : Date.parse(s)) : NaN; }; var a = String("2025-10-12"), b = String("2025-11-02"), x = p(a), y = p(b); return isNaN(x) || isNaN(y) ? a + " – " + b : new Intl.DateTimeFormat(String("en"), { month: "short", day: "numeric", year: "numeric" }).formatRange(new Date(x), new Date(y)); } catch (e) { return String("2025-10-12") + " – " + String("2025-11-02"); } })(), []));

    const __node_5 = walk_path(root, [0, 4], "data-rsjs-bind", "5");
    __rsjs_disposers.push(bind_text(__node_5, () => (function(){ try { var r = new Intl.DisplayNames([String("en")], { type: String("region") }).of(String("BR")); return typeof r === "string" && r.length > 0 ? r : String("BR"); } catch (e) { return String("BR"); } })(), []));

    const __node_6 = walk_path(root, [0, 5], "data-rsjs-bind", "6");
    __rsjs_disposers.push(bind_text(__node_6, () => (function(){ try { var n = Number(3n); return isFinite(n) ? new Intl.RelativeTimeFormat(String("en"), { numeric: "auto" }).format(n, String("day")) : String(3n) + " " + String("day"); } catch (e) { return String(3n) + " " + String("day"); } })(), []));

    const __node_7 = walk_path(root, [0, 6], "data-rsjs-bind", "7");
    __rsjs_disposers.push(bind_text(__node_7, () => (function(){ try { var n = Number(-1); return isFinite(n) ? new Intl.RelativeTimeFormat(String("en"), { numeric: "auto" }).format(n, String("day")) : String(-1) + " " + String("day"); } catch (e) { return String(-1) + " " + String("day"); } })(), []));

    const __node_8 = walk_path(root, [0, 7], "data-rsjs-bind", "8");
    __rsjs_disposers.push(bind_text(__node_8, () => (function(){ try { var v = 1234n, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en")).format(n) : String(1234n); } catch (e) { return String(1234n); } })(), []));

    const __node_9 = walk_path(root, [0, 8], "data-rsjs-bind", "9");
    __rsjs_disposers.push(bind_text(__node_9, () => (function(){ try { var v = 9007199254740993n, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en")).format(n) : String(9007199254740993n); } catch (e) { return String(9007199254740993n); } })(), []));

    const __node_10 = walk_path(root, [0, 9], "data-rsjs-bind", "10");
    __rsjs_disposers.push(bind_text(__node_10, () => (function(){ try { var v = 9223372036854775807n, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en")).format(n) : String(9223372036854775807n); } catch (e) { return String(9223372036854775807n); } })(), []));

    const __node_11 = walk_path(root, [0, 10], "data-rsjs-bind", "11");
    __rsjs_disposers.push(bind_text(__node_11, () => (function(){ try { var v = 1200, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en"), { notation: "compact" }).format(n) : String(1200); } catch (e) { return String(1200); } })(), []));

    const __node_12 = walk_path(root, [0, 11], "data-rsjs-bind", "12");
    __rsjs_disposers.push(bind_text(__node_12, () => (function(){ try { var v = 1234567890123456789n, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en"), { notation: "compact" }).format(n) : String(1234567890123456789n); } catch (e) { return String(1234567890123456789n); } })(), []));

    const __node_13 = walk_path(root, [0, 12], "data-rsjs-bind", "13");
    __rsjs_disposers.push(bind_text(__node_13, () => (function(){ try { var v = 19.99, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en"), { style: "currency", currency: String("USD") }).format(n) : String("USD") + " " + String(19.99); } catch (e) { return String("USD") + " " + String(19.99); } })(), []));

    const __node_14 = walk_path(root, [0, 13], "data-rsjs-bind", "14");
    __rsjs_disposers.push(bind_text(__node_14, () => (function(){ try { var v = 9007199254740993n, n = typeof v === "bigint" ? v : Number(v); return (typeof n === "bigint" || isFinite(n)) ? new Intl.NumberFormat(String("en"), { style: "currency", currency: String("USD") }).format(n) : String("USD") + " " + String(9007199254740993n); } catch (e) { return String("USD") + " " + String(9007199254740993n); } })(), []));

    const __node_19 = walk_path(root, [0, 16], "data-rsjs-bind", "19");
    __rsjs_disposers.push(bind_text(__node_19, () => __sig_0.get(), [__sig_0]));

    const __node_20 = walk_path(root, [0, 17], "data-rsjs-bind", "20");
    __rsjs_disposers.push(bind_text(__node_20, () => __sig_1.get(), [__sig_1]));

    const __node_21 = walk_path(root, [0, 18], "data-rsjs-bind", "21");
    __rsjs_disposers.push(bind_text(__node_21, () => __sig_2.get(), [__sig_2]));

    const __node_22 = walk_path(root, [0, 19], "data-rsjs-bind", "22");
    __rsjs_disposers.push(bind_text(__node_22, () => __sig_3.get(), [__sig_3]));

    const __node_23 = walk_path(root, [0, 20], "data-rsjs-bind", "23");
    __rsjs_disposers.push(bind_text(__node_23, () => __sig_4.get(), [__sig_4]));

    const __node_24 = walk_path(root, [0, 21], "data-rsjs-bind", "24");
    __rsjs_disposers.push(bind_text(__node_24, () => __sig_5.get(), [__sig_5]));

    __rsjs_disposers.push(bind_delegated_events(root, "click", new Map([
        ["15", __handler_0],
        ["17", __handler_1],
    ])));
    return () => dispose_all(__rsjs_disposers, "rsjs bindings");
});
