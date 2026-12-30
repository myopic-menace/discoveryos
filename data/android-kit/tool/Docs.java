import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.regex.*;
import java.util.stream.*;
import java.util.zip.ZipFile;

/** Answers from Android's own outline: which classes there are, and how each part is written. */
class Docs {
    /** Words the compiler puts around the names. */
    static final Set<String> NOISE = Set.of("cannot", "find", "symbol", "method", "location", "variable", "class", "type", "interface", "package", "error", "the", "and", "for", "src", "forge", "app", "java", "constructor", "given", "types", "argument", "arguments", "applied", "required", "found", "incompatible", "converted", "String", "int", "long", "boolean", "float", "how", "does");

    static void find(String ask) throws Exception {
        List<String> words = Arrays.stream(ask.split("[^\\w.$]+")).map(w -> w.replaceAll("^\\.+|\\.+$", "")).filter(w -> w.length() > 2 && !NOISE.contains(w)).distinct().toList();
        if (words.isEmpty()) throw new Kit.Wrong("Say a class or a method: android docs AlarmManager setExact");
        try (ZipFile z = new ZipFile(Kit.ROOT.resolve("platform/android-stubs-src.jar").toFile())) {
            List<String> names = z.stream().map(e -> e.getName()).filter(n -> n.endsWith(".java") && !n.endsWith("-info.java")).map(n -> n.substring(0, n.length() - 5).replace('/', '.')).sorted().toList();
            // Classes named in the question; of two alike, Android's own and the shorter name.
            Map<String, Set<String>> want = new LinkedHashMap<>();
            for (String w : words) for (String part : w.split("\\.")) {
                if (part.isEmpty() || !Character.isUpperCase(part.charAt(0))) continue;
                var same = names.stream().filter(n -> n.endsWith("." + part)).toList();
                var full = same.stream().filter(n -> (w + ".").startsWith(n + ".")).toList();
                (full.isEmpty() ? same : full).stream().sorted(Comparator.comparing((String n) -> !n.startsWith("android.")).thenComparing(String::length)).limit(1).forEach(n -> want.put(n, new HashSet<>()));
            }
            Set<String> own = want.keySet().stream().map(n -> n.substring(n.lastIndexOf('.') + 1)).collect(Collectors.toSet());
            List<String> parts = words.stream().flatMap(w -> Arrays.stream(w.split("\\."))).filter(w -> w.length() > 2 && !own.contains(w) && !Character.isUpperCase(w.charAt(0))).map(w -> w.toLowerCase(Locale.ROOT)).distinct().toList();
            int shown = 0;
            for (String c0 : want.keySet()) {
                String c = c0;
                if (shown++ == 3) break;
                String text = new String(z.getInputStream(z.getEntry(c.replace('.', '/') + ".java")).readAllBytes(), StandardCharsets.UTF_8).replaceAll("(?s)/\\*.*?\\*/", "").replaceAll("\"(?:[^\"\\\\\n]|\\\\.)*\"|'[{}\"]'", "\"\""), in = c.substring(c.lastIndexOf('.') + 1);
                // Notification.Builder: the part of the file that is Builder's.
                String inner = words.stream().filter(w -> w.matches("(?:.*\\.)?" + in + "\\.[A-Z].*")).map(w -> w.replaceAll("^(?:.*\\.)?" + in + "\\.(\\w+).*", "$1")).findFirst().orElse(null);
                String part = inner == null ? null : inside(text, inner);
                if (part != null) c += "." + inner;
                List<String> l = lines(part != null ? part : text);
                List<String> near = l.stream().filter(m -> parts.stream().anyMatch(p -> name(m).contains(p))).toList();
                // Nothing by that name: those that look most like it (createNotificationChanel).
                if (near.isEmpty()) near = l.stream().filter(m -> parts.stream().anyMatch(p -> far(name(m), p) <= Math.max(1, p.length() / 5))).toList();
                System.out.println("== " + c + (near.isEmpty() && !parts.isEmpty() ? " (nothing in it is called " + String.join(" or ", parts) + "; it has:)" : ""));
                (near.isEmpty() ? l.stream().filter(m -> !m.contains(" static final ")) : near.stream()).limit(near.isEmpty() ? 50 : 24).forEach(System.out::println);
            }
            if (shown > 0) return;
            // No class named: those whose names hold the words, the best first.
            Map<String, Long> hits = new HashMap<>();
            for (String n : names) if (n.startsWith("android.")) { long h = parts.stream().filter(n.toLowerCase(Locale.ROOT)::contains).count(); if (h > 0) hits.put(n, h); }
            if (hits.isEmpty()) System.out.println("Nothing in Android is called that.");
            hits.entrySet().stream().sorted(Comparator.comparing((Map.Entry<String, Long> e) -> -e.getValue()).thenComparing(e -> e.getKey().length())).limit(20).forEach(e -> System.out.println(e.getKey()));
        }
    }

    /** The body of a class written right inside this one. */
    static String inside(String text, String name) {
        Matcher m = Pattern.compile("(?m)^public [\\w ]*(?:class|interface) " + name + "\\b[^{]*\\{").matcher(text);
        while (m.find()) {
            if (deep(text.substring(0, m.start())) != 1) continue;
            int deep = 1, i = m.end();
            for (; i < text.length() && deep > 0; i++) deep += text.charAt(i) == '{' ? 1 : text.charAt(i) == '}' ? -1 : 0;
            return "class " + name + " {\n" + text.substring(m.end(), i);
        }
        return null;
    }

    static int deep(String t) { int n = 0; for (int i = 0; i < t.length(); i++) n += t.charAt(i) == '{' ? 1 : t.charAt(i) == '}' ? -1 : 0; return n; }

    /** Only what stands in the class itself: nothing in its methods, or in the classes inside it. */
    static String own(String t) {
        StringBuilder b = new StringBuilder();
        int n = 0;
        for (int i = 0; i < t.length(); i++) {
            char c = t.charAt(i);
            if (c == '{' && ++n == 2) b.append(c);
            if (c == '}') n--;
            if (n == 1 && c != '{' && c != '}') b.append(c);
        }
        return b.toString();
    }

    /** Everything public in a class, one a line, without what nobody writes. */
    static List<String> lines(String text) {
        String bare = own(text).replaceAll("@Deprecated[^;{]*[;{]", "").replaceAll("@[\\w.]+(\\([^)]*\\))? ?", "");
        List<String> l = new ArrayList<>();
        Matcher m = Pattern.compile("(?m)^(public [^;{]*)[;{]").matcher(bare);
        while (m.find()) l.add(m.group(1).strip().replaceAll("\\s+", " ").replaceAll("\\b(?:[a-z]\\w*\\.)+(?=[A-Z])", "").substring(7));
        return l;
    }

    /** How many letters differ. */
    static int far(String a, String b) {
        int[] row = IntStream.rangeClosed(0, b.length()).toArray();
        for (int i = 1; i <= a.length(); i++) {
            int left = row[0]++, up;
            for (int j = 1; j <= b.length(); j++) { up = row[j]; row[j] = Math.min(Math.min(row[j], row[j - 1]) + 1, left + (a.charAt(i - 1) == b.charAt(j - 1) ? 0 : 1)); left = up; }
        }
        return row[b.length()];
    }

    static String name(String m) { String b = m.replaceAll("[(=].*", "").strip(); return b.substring(b.lastIndexOf(' ') + 1).toLowerCase(Locale.ROOT); }
}
