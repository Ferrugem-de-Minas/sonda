package io.github.ferrugemdeminas.sonda;

import java.util.HashMap;
import java.util.Map;
import javax.security.auth.login.AppConfigurationEntry;
import javax.security.auth.login.Configuration;

/**
 * Logs in with Kerberos, whatever name each driver gives to its login. The
 * ticket is the one of the person ({@code kinit}, or the login of the
 * computer), unless there is a keytab.
 */
final class Kerberos {
    private Kerberos() {}

    static void use(Map<?, ?> how) {
        String principal = text(how, "principal");
        String keytab = text(how, "keytab");
        String conf = text(how, "conf");
        if (!conf.isEmpty()) System.setProperty("java.security.krb5.conf", conf);
        // Drivers may ask for the ticket without a login of their own.
        System.setProperty("javax.security.auth.useSubjectCredsOnly", "false");
        Map<String, String> options = new HashMap<>();
        options.put("doNotPrompt", "true");
        options.put("refreshKrb5Config", "true");
        if (!principal.isEmpty()) options.put("principal", principal);
        if (keytab.isEmpty()) {
            options.put("useTicketCache", "true");
            options.put("renewTGT", "false");
        } else {
            options.put("useKeyTab", "true");
            options.put("keyTab", keytab);
            options.put("storeKey", "true");
        }
        AppConfigurationEntry[] login = {
            new AppConfigurationEntry("com.sun.security.auth.module.Krb5LoginModule", AppConfigurationEntry.LoginModuleControlFlag.REQUIRED, options)
        };
        Configuration.setConfiguration(new Configuration() {
            @Override
            public AppConfigurationEntry[] getAppConfigurationEntry(String name) {
                return login;
            }
        });
    }

    private static String text(Map<?, ?> how, String name) {
        Object value = how.get(name);
        return value == null ? "" : value.toString().trim();
    }
}
