# sshd mínimo para pruebas reales (spec §12). La llave pública llega por PUBKEY;
# las host keys se generan al construir la imagen.
FROM alpine:3.21
RUN apk add --no-cache openssh \
 && ssh-keygen -A \
 && adduser -D hangar \
 && sed -i 's/^hangar:!/hangar:*/' /etc/shadow
EXPOSE 22
CMD ["sh", "-c", "install -d -m 700 -o hangar /home/hangar/.ssh && printf '%s\\n' \"$PUBKEY\" > /home/hangar/.ssh/authorized_keys && chown hangar /home/hangar/.ssh/authorized_keys && chmod 600 /home/hangar/.ssh/authorized_keys && exec /usr/sbin/sshd -D -e"]
