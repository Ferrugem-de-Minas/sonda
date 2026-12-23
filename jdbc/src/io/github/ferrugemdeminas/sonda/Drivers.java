package io.github.ferrugemdeminas.sonda;

import java.io.File;
import java.io.IOException;
import java.lang.reflect.Modifier;
import java.net.MalformedURLException;
import java.net.URL;
import java.net.URLClassLoader;
import java.sql.Driver;
import java.sql.DriverPropertyInfo;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Enumeration;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.Set;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;

/** Loads drivers from their JARs, away from this program's own classes. */
final class Drivers {
    private Drivers() {}

    static Driver load(List<?> jars, String className) throws Exception {
        URLClassLoader loader = loader(jars);
        String name = className;
        if (name == null || name.isEmpty()) {
            List<Object> found = classes(jars, loader);
            if (found.isEmpty()) throw new ClassNotFoundException("no JDBC driver in the chosen files");
            name = (String) found.get(0);
        }
        // Drivers look up their own parts through the thread's loader.
        Thread.currentThread().setContextClassLoader(loader);
        return (Driver) Class.forName(name, true, loader).getDeclaredConstructor().newInstance();
    }

    private static URLClassLoader loader(List<?> jars) throws MalformedURLException {
        URL[] urls = new URL[jars.size()];
        for (int i = 0; i < urls.length; i++) urls[i] = new File((String) jars.get(i)).toURI().toURL();
        return new URLClassLoader(urls, ClassLoader.getPlatformClassLoader());
    }

    /** The driver classes in the JARs: those declared, or else every one found. */
    static List<Object> classes(List<?> jars) throws Exception {
        try (URLClassLoader loader = loader(jars)) {
            return classes(jars, loader);
        }
    }

    private static List<Object> classes(List<?> jars, URLClassLoader loader) throws IOException {
        Set<String> found = new LinkedHashSet<>();
        Enumeration<URL> declared = loader.findResources("META-INF/services/java.sql.Driver");
        while (declared.hasMoreElements()) {
            java.net.URLConnection file = declared.nextElement().openConnection();
            // A cached JAR would stay open and could not be replaced on Windows.
            file.setUseCaches(false);
            try (java.io.InputStream in = file.getInputStream()) {
                for (String line : new String(in.readAllBytes(), "UTF-8").split("\n")) {
                    String name = line.replaceAll("#.*", "").trim();
                    if (!name.isEmpty() && isDriver(name, loader)) found.add(name);
                }
            }
        }
        if (!found.isEmpty()) return new ArrayList<>(found);
        for (Object jar : jars) {
            try (JarFile file = new JarFile((String) jar)) {
                for (Enumeration<JarEntry> e = file.entries(); e.hasMoreElements();) {
                    String entry = e.nextElement().getName();
                    if (!entry.endsWith(".class") || !entry.contains("Driver") || entry.startsWith("META-INF/")) continue;
                    String name = entry.substring(0, entry.length() - 6).replace('/', '.');
                    if (isDriver(name, loader)) found.add(name);
                }
            }
        }
        return new ArrayList<>(found);
    }

    private static boolean isDriver(String name, ClassLoader loader) {
        try {
            Class<?> c = Class.forName(name, false, loader);
            if (!Driver.class.isAssignableFrom(c) || Modifier.isAbstract(c.getModifiers()) || !Modifier.isPublic(c.getModifiers())) return false;
            c.getConstructor();
            return true;
        } catch (Throwable e) {
            return false;
        }
    }

    /** The settings the driver says it accepts. */
    static List<Object> properties(Driver driver, String url) {
        List<Object> out = new ArrayList<>();
        DriverPropertyInfo[] all;
        try {
            all = driver.getPropertyInfo(url, new Properties());
        } catch (Exception | LinkageError e) {
            return out;
        }
        if (all == null) return out;
        for (DriverPropertyInfo p : all) {
            if (p == null || p.name == null) continue;
            Map<String, Object> one = new LinkedHashMap<>();
            one.put("name", p.name);
            one.put("value", p.value == null || p.name.toLowerCase().contains("password") ? null : p.value);
            one.put("description", p.description);
            one.put("required", p.required);
            one.put("choices", p.choices == null ? null : new ArrayList<Object>(Arrays.asList(p.choices)));
            out.add(one);
        }
        return out;
    }
}
