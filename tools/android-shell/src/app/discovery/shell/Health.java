package app.discovery.shell;

import android.annotation.TargetApi;
import android.content.Context;
import android.content.SharedPreferences;
import android.health.connect.AggregateRecordsGroupedByPeriodResponse;
import android.health.connect.AggregateRecordsRequest;
import android.health.connect.HealthConnectException;
import android.health.connect.HealthConnectManager;
import android.health.connect.LocalTimeRangeFilter;
import android.health.connect.datatypes.AggregationType;
import android.health.connect.datatypes.HeartRateRecord;
import android.health.connect.datatypes.SleepSessionRecord;
import android.health.connect.datatypes.StepsRecord;
import android.health.connect.datatypes.WeightRecord;
import android.health.connect.datatypes.units.Mass;
import android.os.OutcomeReceiver;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.Period;
import java.util.List;

/** Health Connect, read only, a number for each day. It is part of Android from version 14 on. */
@TargetApi(34)
final class Health {
    private Health() {
    }

    interface Then {
        void got(JSONArray days, String wrong);
    }

    static List<String> permissions(String kind) {
        switch (kind) {
            case "steps":
                return List.of("android.permission.health.READ_STEPS");
            case "sleep":
                return List.of("android.permission.health.READ_SLEEP");
            case "weight":
                return List.of("android.permission.health.READ_WEIGHT");
            case "heart":
                return List.of("android.permission.health.READ_HEART_RATE");
            default:
                return List.of();
        }
    }

    static boolean here(Context c) {
        return c.getSystemService(HealthConnectManager.class) != null;
    }

    static void read(Page p, int id, String kind, int days) {
        ask(p.c, kind, days, (got, wrong) -> p.answer(id, wrong == null, wrong == null ? got : wrong));
    }

    static void steps(Page p, int id) {
        ask(p.c, "steps", 30, (got, wrong) -> {
            if (wrong != null) {
                p.answer(id, false, wrong);
                return;
            }
            try {
                String today = LocalDate.now().toString();
                JSONArray all = new JSONArray();
                double now = 0;
                for (int i = 0; i < got.length(); i++) {
                    JSONObject d = got.getJSONObject(i);
                    now = d.getString("date").equals(today) ? d.getDouble("value") : now;
                    all.put(new JSONObject().put("date", d.getString("date")).put("steps", Math.round(d.getDouble("value"))));
                }
                p.answer(id, true, new JSONObject().put("today", Math.round(now)).put("days", all));
            } catch (JSONException e) {
                p.answer(id, false, "The steps could not be read.");
            }
        });
    }

    private static void ask(Context c, String kind, int days, Then then) {
        switch (kind) {
            case "steps":
                ask(c, kind, days, StepsRecord.STEPS_COUNT_TOTAL, null, null, then);
                break;
            case "sleep":
                ask(c, kind, days, SleepSessionRecord.SLEEP_DURATION_TOTAL, null, null, then);
                break;
            case "weight":
                ask(c, kind, days, WeightRecord.WEIGHT_AVG, null, null, then);
                break;
            default:
                ask(c, kind, days, HeartRateRecord.BPM_AVG, HeartRateRecord.BPM_MIN, HeartRateRecord.BPM_MAX, then);
        }
    }

    private static <T> void ask(Context c, String kind, int days, AggregationType<T> what, AggregationType<T> low, AggregationType<T> high, Then then) {
        // A night belongs to the day it ends on, so sleep is counted from noon to noon.
        boolean night = kind.equals("sleep");
        LocalDateTime to = LocalDate.now().plusDays(1).atStartOfDay(), from = to.minusDays(days);
        if (night) {
            to = to.minusHours(12);
            from = from.minusHours(12);
        }
        AggregateRecordsRequest.Builder<T> b = new AggregateRecordsRequest.Builder<>(new LocalTimeRangeFilter.Builder().setStartTime(from).setEndTime(to).build());
        b.addAggregationType(what);
        if (low != null) {
            b.addAggregationType(low).addAggregationType(high);
        }
        SharedPreferences last = c.getSharedPreferences("health", Context.MODE_PRIVATE);
        c.getSystemService(HealthConnectManager.class).aggregateGroupByPeriod(b.build(), Period.ofDays(1), c.getMainExecutor(), new OutcomeReceiver<>() {
            @Override
            public void onResult(List<AggregateRecordsGroupedByPeriodResponse<T>> got) {
                JSONArray out = new JSONArray();
                try {
                    for (AggregateRecordsGroupedByPeriodResponse<T> r : got) {
                        if (r.get(what) == null) {
                            continue;
                        }
                        JSONObject d = new JSONObject().put("date", r.getStartTime().toLocalDate().plusDays(night ? 1 : 0).toString()).put("value", number(kind, r.get(what)));
                        if (low != null) {
                            d.put("low", number(kind, r.get(low))).put("high", number(kind, r.get(high)));
                        }
                        out.put(d);
                    }
                    last.edit().putString(kind + days, out.toString()).apply();
                    then.got(out, null);
                } catch (JSONException e) {
                    then.got(null, "Health Connect gave something unreadable.");
                }
            }

            @Override
            public void onError(HealthConnectException e) {
                // With the app closed Android doesn't let it read: the last numbers do for a widget.
                try {
                    then.got(new JSONArray(last.getString(kind + days, "")), null);
                } catch (JSONException none) {
                    then.got(null, "Health Connect could not be read.");
                }
            }
        });
    }

    /** Hours for sleep, kilograms for weight, else the number itself. */
    private static double number(String kind, Object v) {
        double d = v instanceof Mass ? ((Mass) v).getInGrams() / 1000 : v instanceof Number ? ((Number) v).doubleValue() : 0;
        return Math.round((kind.equals("sleep") ? d / 3_600_000 : d) * 100) / 100.0;
    }
}
