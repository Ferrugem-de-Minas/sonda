#!/bin/sh
# The image turns TCP forwarding off; the tunnel tests need it on.
sed -i 's/^AllowTcpForwarding.*/AllowTcpForwarding yes/' /config/sshd/sshd_config 2>/dev/null
grep -q '^AllowTcpForwarding yes' /config/sshd/sshd_config 2>/dev/null || echo 'AllowTcpForwarding yes' >> /config/sshd/sshd_config
