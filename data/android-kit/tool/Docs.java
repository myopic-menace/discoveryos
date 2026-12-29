import java.lang.reflect.*;
import java.net.*;
import java.util.*;
import java.util.stream.*;
import java.util.zip.ZipFile;

/** Answers from android.jar itself: which classes there are, and how each part is written. */
class Docs {
    static void find(String ask) throws Exception {
        List<String> words = Arrays.stream(ask.split("[^\\w.$]+")).filter(w -> w.length() > 2).distinct().toList();
        if (words.isEmpty()) throw new Kit.Wrong("Say a class or a method: android docs AlarmManager setExact");
        List<String> names = new ArrayList<>();
        try (ZipFile z = new ZipFile(Kit.JAR.toFile())) {
            z.stream().map(e -> e.getName()).filter(n -> n.endsWith(".class") && !n.matches(".*\\$\\d+\\.class")).forEach(n -> names.add(n.replace('/', '.').replaceAll("\\.class$", "")));
        }
        // Classes named in the question, a full name before a short one, Android's before Java's.
        Set<String> classes = new LinkedHashSet<>();
        for (String w : words) {
            String n = w.contains(".") ? w : null, s = w.substring(w.lastIndexOf('.') + 1);
            names.stream().filter(c -> c.equals(n) || c.replace('$', '.').equals(n)).forEach(classes::add);
            names.stream().filter(c -> Character.isUpperCase(s.charAt(0)) && c.substring(Math.max(c.lastIndexOf('.'), c.lastIndexOf('$')) + 1).equals(s))
                .sorted(Comparator.comparing((String c) -> !c.startsWith("android.")).thenComparing(String::length)).limit(2).forEach(classes::add);
        }
        List<String> parts = words.stream().map(w -> w.substring(w.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT)).toList();
        try (var load = new URLClassLoader(new URL[] {Kit.JAR.toUri().toURL()}, ClassLoader.getPlatformClassLoader())) {
            int shown = 0;
            for (String c : classes) {
                if (shown++ == 4) break;
                Class<?> k = Class.forName(c, false, load);
                List<String> l = members(k);
                List<String> near = l.stream().filter(m -> parts.stream().anyMatch(w -> !k.getSimpleName().toLowerCase(Locale.ROOT).equals(w) && name(m).contains(w))).toList();
                System.out.println("== " + k.toGenericString().replaceAll("^public |abstract |static |final ", "") + (k.getSuperclass() == null || k.getSuperclass() == Object.class ? "" : " extends " + k.getSuperclass().getName()));
                (near.isEmpty() ? l : near).stream().limit(near.isEmpty() ? 60 : 30).forEach(System.out::println);
            }
            if (shown > 0) return;
            // No class named: classes whose names hold the words, best first.
            Map<String, Long> hits = new HashMap<>();
            for (String n : names) if (n.startsWith("android.")) { long h = parts.stream().filter(w -> n.toLowerCase(Locale.ROOT).contains(w)).count(); if (h > 0) hits.put(n, h); }
            if (hits.isEmpty()) System.out.println("Nothing in Android is called that.");
            hits.entrySet().stream().sorted(Comparator.comparing((Map.Entry<String, Long> e) -> -e.getValue()).thenComparing(e -> e.getKey().length())).limit(20).forEach(e -> System.out.println(e.getKey().replace('$', '.')));
        }
    }

    static String name(String m) { String b = m.contains("(") ? m.substring(0, m.indexOf('(')) : m.replaceAll(" = .*", ""); return b.substring(b.lastIndexOf(' ') + 1).toLowerCase(Locale.ROOT); }

    static List<String> members(Class<?> k) {
        List<String> l = new ArrayList<>();
        for (Constructor<?> c : k.getConstructors()) l.add("new " + k.getSimpleName() + "(" + args(c) + ")");
        for (Method m : k.getMethods()) if (m.getDeclaringClass() != Object.class && !m.isSynthetic() && !m.isAnnotationPresent(Deprecated.class))
            l.add((Modifier.isStatic(m.getModifiers()) ? "static " : "") + shorter(m.getGenericReturnType()) + " " + m.getName() + "(" + args(m) + ")");
        for (Field f : k.getFields()) if (f.getDeclaringClass() == k) l.add("static " + shorter(f.getGenericType()) + " " + f.getName());
        return l.stream().distinct().sorted(Comparator.comparing((String s) -> s.startsWith("new ") ? 0 : s.contains("(") ? 1 : 2).thenComparing(Docs::name)).toList();
    }

    static String args(Executable e) { return Arrays.stream(e.getGenericParameterTypes()).map(Docs::shorter).collect(Collectors.joining(", ")); }

    static String shorter(java.lang.reflect.Type t) { return t.getTypeName().replaceAll("\\b[a-z][\\w]*\\.(?=[\\w.$]*[A-Z])", "").replace('$', '.'); }
}
