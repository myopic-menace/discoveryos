package forge.app;

import android.content.Context;
import android.content.pm.PackageManager;
import android.health.connect.AggregateRecordsRequest;
import android.health.connect.AggregateRecordsResponse;
import android.health.connect.HealthConnectException;
import android.health.connect.HealthConnectManager;
import android.health.connect.InsertRecordsResponse;
import android.health.connect.LocalTimeRangeFilter;
import android.health.connect.ReadRecordsRequestUsingFilters;
import android.health.connect.ReadRecordsResponse;
import android.health.connect.datatypes.Metadata;
import android.health.connect.datatypes.StepsRecord;
import android.health.connect.datatypes.WeightRecord;
import android.health.connect.datatypes.units.Mass;
import android.os.Build;
import android.os.OutcomeReceiver;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.List;
import java.util.function.Consumer;

// <part>
/** Health Connect: what the watch and other apps know. Part of the phone itself since Android 14 (API 34). */
final class Health {
    static final String[] ASKED = {"android.permission.health.READ_STEPS", "android.permission.health.READ_WEIGHT", "android.permission.health.WRITE_WEIGHT"};

    private Health() {}

    static boolean here(Context c) { return Build.VERSION.SDK_INT >= 34 && c.getSystemService(HealthConnectManager.class) != null; }

    /** The person may allow only some of them. */
    static boolean may(Context c, String what) { return c.checkSelfPermission(what) == PackageManager.PERMISSION_GRANTED; }

    /** Steps on a day, each counted once though the phone and the watch both wrote them. -1 when it can't be read. */
    static void steps(Context c, LocalDate day, Consumer<Long> then) {
        var when = new LocalTimeRangeFilter.Builder().setStartTime(day.atStartOfDay()).setEndTime(day.plusDays(1).atStartOfDay()).build();
        var ask = new AggregateRecordsRequest.Builder<Long>(when).addAggregationType(StepsRecord.STEPS_COUNT_TOTAL).build();
        c.getSystemService(HealthConnectManager.class).aggregate(ask, c.getMainExecutor(), new OutcomeReceiver<AggregateRecordsResponse<Long>, HealthConnectException>() {
            @Override public void onResult(AggregateRecordsResponse<Long> r) { Long n = r.get(StepsRecord.STEPS_COUNT_TOTAL); then.accept(n == null ? 0 : n); }
            @Override public void onError(HealthConnectException e) { then.accept(-1L); }
        });
    }

    /** The newest weight of the last 30 days in kilograms, or null. */
    static void weight(Context c, Consumer<Double> then) {
        var when = new LocalTimeRangeFilter.Builder().setStartTime(LocalDateTime.now().minusDays(30)).setEndTime(LocalDateTime.now().plusDays(1)).build();
        var ask = new ReadRecordsRequestUsingFilters.Builder<>(WeightRecord.class).setTimeRangeFilter(when).setAscending(false).setPageSize(1).build();
        c.getSystemService(HealthConnectManager.class).readRecords(ask, c.getMainExecutor(), new OutcomeReceiver<ReadRecordsResponse<WeightRecord>, HealthConnectException>() {
            @Override public void onResult(ReadRecordsResponse<WeightRecord> r) { then.accept(r.getRecords().isEmpty() ? null : r.getRecords().get(0).getWeight().getInGrams() / 1000); }
            @Override public void onError(HealthConnectException e) { then.accept(null); }
        });
    }

    static void saveWeight(Context c, double kg, Consumer<Boolean> then) {
        var r = new WeightRecord.Builder(new Metadata.Builder().build(), Instant.now(), Mass.fromGrams(kg * 1000)).build();
        c.getSystemService(HealthConnectManager.class).insertRecords(List.of(r), c.getMainExecutor(), new OutcomeReceiver<InsertRecordsResponse, HealthConnectException>() {
            @Override public void onResult(InsertRecordsResponse x) { then.accept(true); }
            @Override public void onError(HealthConnectException e) { then.accept(false); }
        });
    }
}
// </part>
